//! Choosing a template for one chat, and sending it with its values.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use blank_whatsapp::{
    Category, Refusal, SendTemplate, Template,
    refusals::chats::{no_offers_to_us, stopped_offers},
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Task, Window, prelude::*,
};

use super::{send::run, to_whom::ToWhom};
use crate::whatsapp::{
    Frame, PlaceView,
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
    to: Option<ToWhom>,
    /// It is known by now whether there is a chat.
    looked: bool,
    chooser: Option<(Entity<TemplateChooser>, Subscription)>,
    refused: Rc<RefCell<Refused>>,
    reading: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl ChooseTemplate {
    pub fn new(chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            chat,
            to: None,
            looked: false,
            chooser: None,
            refused: Rc::default(),
            reading: None,
            sending: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let to = ToWhom::read(store, &self.chat, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let to = to.await;
            this.update(cx, |this, cx| {
                this.to = to;
                this.looked = true;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Makes the chooser once it is known who gets the template.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().cloned().filter(|_| self.looked) else {
            return;
        };
        let standing = store.read(cx).whatsapp();
        let numbers = standing.into_iter().flat_map(|standing| &standing.numbers);
        let numbers: Vec<String> = numbers.map(|number| number.name.clone()).collect();
        let chat = self.to.as_ref().map(|to| &to.chat);
        let from = chat.map(|chat| &chat.number).or(numbers.first());
        let from = from.cloned().unwrap_or_default();
        let named = chat.filter(|chat| !chat.is_group).map(|chat| &chat.person);
        let first = named.and_then(|name| name.split_whitespace().next());
        let sending = SendingTo {
            numbers,
            from: from.clone(),
            person: first.map(str::to_string),
            judge: Some(self.judge()),
        };
        let business = self.to.as_ref().map_or(from, ToWhom::business_name);
        let why = ChooseFor {
            business: business.into(),
            sending: Some(sending),
            ..ChooseFor::default()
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
        let phone = chat.and_then(|chat| chat.phone.as_deref());
        let in_the_us = phone.is_some_and(|phone| phone.starts_with("+1 "));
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
            })
            .ok();
        }));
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
