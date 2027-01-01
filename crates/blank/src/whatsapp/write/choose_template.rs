//! Choosing a template for one chat, and sending it with its values.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use blank_core::Filter;
use blank_protocol::whatsapp::TemplateOf;
use blank_whatsapp::{
    Category, Refusal, SendTemplate, Template,
    refusals::chats::{no_offers_to_us, stopped_offers},
    rules::address::is_us_phone,
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, SharedString,
    Subscription, Task, Window, prelude::*,
};

use super::{
    send::run,
    to_whom::{ToWhom, business_on, name_on_phone, once_known},
};
use crate::whatsapp::{
    Frame, PlaceView, Somebody,
    chats::Files,
    frame::first_why,
    parts::{ChooseFor, ChooserEvent, Dialog, Judge, SendingTo, TakenTemplate, TemplateChooser},
};

/// What the server said no to, until something in it is changed.
#[derive(Default)]
struct Refused {
    name: String,
    values: BTreeMap<String, String>,
    why: Vec<Refusal>,
}

/// The window that chooses a template and fills in its variables.
pub struct ChooseTemplate {
    frame: Frame,
    focus: FocusHandle,
    /// The id of the chat, or a phone number when there is no chat yet.
    chat: String,
    /// Who it is when there is no chat with them yet.
    new: Option<Somebody>,
    /// The template that is chosen at first, and what its fields hold then.
    first: Option<TemplateOf>,
    values: BTreeMap<String, String>,
    /// Only templates that ask whether the business may call.
    asks_to_call: bool,
    to: Option<ToWhom>,
    /// What their phone shows above the chat.
    business: String,
    /// It is known by now whether there is a chat.
    looked: bool,
    chooser: Option<(Entity<TemplateChooser>, Subscription)>,
    /// The pictures on the phone.
    files: Entity<Files>,
    _pictured: Subscription,
    refused: Rc<RefCell<Refused>>,
    known: Option<Subscription>,
    reading: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl ChooseTemplate {
    pub fn new(chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            chat,
            new: None,
            first: None,
            values: BTreeMap::new(),
            asks_to_call: false,
            to: None,
            business: String::new(),
            looked: false,
            chooser: None,
            files,
            _pictured: pictured,
            refused: Rc::default(),
            known: None,
            reading: None,
            sending: None,
        };
        this.known = once_known(this.frame.store().cloned(), &mut this, cx, Self::read);
        this
    }

    /// Says who gets it when there is no chat with them yet.
    pub fn writing_to(mut self, new: Option<Somebody>) -> Self {
        self.new = new;
        self
    }

    /// Chooses a template at first, in place of the first of the list, and fills in `values`.
    pub fn starting_with(mut self, template: TemplateOf, values: BTreeMap<String, String>) -> Self {
        self.first = Some(template);
        self.values = values;
        self
    }

    /// Offers only the templates that ask whether the business may call.
    pub fn asking_to_call(mut self) -> Self {
        self.asks_to_call = true;
        self
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let to = ToWhom::read(&store, &self.chat, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let to = to.await;
            let known = this.update(cx, |this, cx| {
                let business = to.as_ref().map(|to| to.business.clone());
                this.to = to;
                (this.from(cx), business)
            });
            let Ok((from, business)) = known else {
                return;
            };
            let business = match business {
                Some(business) => business,
                None => cx.update(|cx| business_on(&store, &from, cx)).await,
            };
            this.update(cx, |this, cx| {
                this.business = name_on_phone(&business, &from);
                this.looked = true;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The names of the numbers of the business.
    fn numbers(&self, cx: &App) -> Vec<String> {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let numbers = standing.into_iter().flat_map(|standing| &standing.numbers);
        numbers.map(|number| number.name.clone()).collect()
    }

    /// The number the chat is on, or the first one.
    fn from(&self, cx: &App) -> String {
        let chat = self.to.as_ref().map(|to| to.chat.number.clone());
        let new = self.new.as_ref().map(|new| new.number.clone());
        let from = chat.or(new);
        from.or_else(|| self.numbers(cx).into_iter().next())
            .unwrap_or_default()
    }

    /// Makes the chooser once it is known who gets the template.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().cloned().filter(|_| self.looked) else {
            return;
        };
        let chat = self.to.as_ref().map(|to| &to.chat);
        let new = self.new.as_ref();
        let named = chat.filter(|chat| !chat.is_group).map(|chat| &chat.person);
        let named = named.or(new.map(|new| &new.name));
        let first = named.and_then(|name| name.split_whitespace().next());
        let sending = SendingTo {
            numbers: self.numbers(cx),
            from: self.from(cx),
            person: first.map(str::to_string),
            values: self.values.clone(),
            judge: Some(self.judge()),
        };
        let files = self.files.clone();
        let asks = self.asks_to_call.then(|| Filter {
            column: "asks_to_call".to_string(),
            keep: vec![true.to_string()],
            from: None,
            to: None,
        });
        let in_group = chat.is_some_and(|chat| chat.is_group).then(for_groups);
        let why = ChooseFor {
            only: asks.into_iter().chain(in_group).collect(),
            business: self.business.clone().into(),
            pictures: Some(Rc::new(move |file, cx| Files::picture(&files, file, cx))),
            chosen: self.first.clone(),
            sending: Some(sending),
        };
        let chooser = cx.new(|cx| TemplateChooser::of_store(why, &store, window, cx));
        let heard = cx.subscribe(&chooser, |this, _, event, cx| match event {
            ChooserEvent::Taken(taken) => this.send(taken, cx),
            ChooserEvent::Closed => this.frame.close_dialog(cx),
        });
        if self.focus.is_focused(window) {
            let focus = chooser.focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.chooser = Some((chooser, heard));
    }

    /// What stands in the way: what is known about the person, and what the server said about
    /// the same template with the same values.
    fn judge(&self) -> Judge {
        let chat = self.to.as_ref().map(|to| &to.chat);
        let stopped = chat.is_some_and(|chat| chat.offers_stopped_at.is_some());
        let new = self.new.as_ref().map(|new| new.phone.as_str());
        let phone = chat.and_then(|chat| chat.phone.as_deref()).or(new);
        let in_the_us = phone.is_some_and(is_us_phone);
        let refused = self.refused.clone();
        Rc::new(move |template: &Template, values, _: &App| {
            if template.category == Category::Marketing && (stopped || in_the_us) {
                return vec![match stopped {
                    true => stopped_offers(),
                    false => no_offers_to_us(),
                }];
            }
            let refused = refused.borrow();
            match refused.name == template.name && refused.values == *values {
                true => refused.why.clone(),
                false => Vec::new(),
            }
        })
    }

    fn send(&mut self, taken: &TakenTemplate, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().filter(|_| self.sending.is_none()) else {
            return;
        };
        let chat = self.to.as_ref().map(|to| to.chat.id.clone());
        let template = SendTemplate {
            to: chat.unwrap_or_else(|| self.chat.clone()),
            from: taken.from.clone(),
            template: taken.template.name.clone(),
            language: Some(taken.template.language.clone()),
            values: taken.values.clone(),
        };
        let sent = run::<SendTemplate>(store, &template, cx);
        let (name, values) = (taken.template.name.clone(), taken.values.clone());
        self.sending = Some(cx.spawn(async move |this, cx| {
            let why = sent.await;
            this.update(cx, |this, cx| {
                this.sending = None;
                if why.is_empty() {
                    this.frame.close_dialog(cx);
                    return;
                }
                this.refused.replace(Refused { name, values, why });
                if let Some((chooser, _)) = &this.chooser {
                    chooser.update(cx, |chooser, cx| chooser.check(cx));
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

/// Leaves only the templates that WhatsApp takes in a group.
fn for_groups() -> Filter {
    Filter {
        column: "for_groups".to_string(),
        keep: vec![true.to_string()],
        from: None,
        to: None,
    }
}

impl PlaceView for ChooseTemplate {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let chooser = self.chooser.as_ref();
        Some(chooser.map_or_else(
            || self.focus.clone(),
            |(chooser, _)| chooser.focus_handle(cx),
        ))
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.sending.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused.borrow().why)
    }
}

impl Render for ChooseTemplate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.chooser.is_none() {
            self.open(window, cx);
        }
        let drawn: AnyElement = match &self.chooser {
            Some((chooser, _)) => chooser.clone().into_any_element(),
            None => {
                let frame = self.frame.clone();
                Dialog::new("Choose a template", &self.focus, move |_, cx| {
                    frame.close_dialog(cx)
                })
                .into_any_element()
            }
        };
        drawn
    }
}
