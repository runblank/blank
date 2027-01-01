//! The messages with more than words in them, each in a window with the phone beside it.

use std::collections::BTreeMap;

use blank_theme::ActiveTheme;
use blank_ui::{Button, PickList, whatsapp::Said};
use blank_whatsapp::{Content, FileRef, Refusal, SendMessage, stops};
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, ImageSource, IntoElement,
    Render, SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    fields::Field,
    people::PeopleMenu,
    products::Goods,
    send::{did_not_work, run},
    to_whom::{ToWhom, once_known},
    upload::Uploads,
    written::Written,
};
use crate::{
    store::Store,
    whatsapp::{
        Frame, PlaceView, Say, Show,
        frame::first_why,
        parts::{Dialog, FormFieldEvent, Mistakes, Notice, phone},
    },
};

/// The message went out.
pub struct Sent;

/// The window that writes one such message.
pub struct SayDialog {
    pub(super) what: Say,
    chat: String,
    frame: Frame,
    focus: FocusHandle,
    to: Option<ToWhom>,
    pub(super) written: Written,
    pub(super) mistakes: Mistakes,
    /// The fields that were shown so far, by the name of what stands in them.
    pub(super) fields: BTreeMap<String, Field>,
    pub(super) picks: BTreeMap<&'static str, (Entity<PickList>, Subscription)>,
    pub(super) people: Option<Entity<PeopleMenu>>,
    pub(super) uploads: Entity<Uploads>,
    pub(super) choosing: Option<Task<()>>,
    /// The field that gets the keys as soon as it is there.
    pub(super) hold: Option<String>,
    /// The card that is open, among the cards of a message.
    pub(super) card: usize,
    /// What a message that shows something from the catalog needs of it.
    pub(super) goods: Option<Goods>,
    /// The id of the message this one answers.
    answers: Option<String>,
    /// What stood in the way when it was sent.
    refused: Vec<Refusal>,
    known: Option<Subscription>,
    reading: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl EventEmitter<Sent> for SayDialog {}

impl SayDialog {
    pub fn new(chat: String, what: Say, frame: Frame, cx: &mut Context<Self>) -> Self {
        let uploads = cx.new(|_| Uploads::new(frame.store().cloned()));
        cx.subscribe(&uploads, Self::uploaded).detach();
        cx.observe(&uploads, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            what,
            chat,
            frame,
            focus: cx.focus_handle(),
            to: None,
            written: Written::new(what),
            mistakes: Mistakes::default(),
            fields: BTreeMap::new(),
            picks: BTreeMap::new(),
            people: None,
            uploads,
            choosing: None,
            hold: None,
            card: 0,
            goods: None,
            answers: None,
            refused: Vec::new(),
            known: None,
            reading: None,
            sending: None,
        };
        if matches!(what, Say::Show(_)) {
            this.goods = Some(Goods::new(&this.frame, cx));
        }
        this.mistakes.set(this.written.mistakes());
        this.known = once_known(this.frame.store().cloned(), &mut this, cx, Self::read);
        this
    }

    /// Answers the message with this id.
    pub fn answering(mut self, message: Option<String>) -> Self {
        self.answers = message;
        self
    }

    pub(super) fn frame(&self) -> &Frame {
        &self.frame
    }

    pub(super) fn store(&self) -> Option<&Entity<Store>> {
        self.frame.store()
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
                this.fill_in(cx);
            })
            .ok();
        }));
    }

    /// Writes what the business says about itself where that is what is mostly sent.
    fn fill_in(&mut self, cx: &mut Context<Self>) {
        if let Some(to) = &self.to {
            let about = &to.business;
            match &mut self.written.content {
                Content::Location(place) if place.name.is_empty() && place.address.is_empty() => {
                    place.name = about.name.clone();
                    place.address = about.address.clone();
                }
                Content::Contact(contact)
                    if contact.name.is_empty() && contact.company.is_empty() =>
                {
                    contact.company = about.name.clone();
                }
                _ => {}
            }
        }
        self.fill_again(cx);
    }

    /// Something in the message changed.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.refused.clear();
        self.mistakes.set(self.written.mistakes());
        self.mark(cx);
        cx.notify();
    }

    /// Marks the fields red that are wrong.
    fn mark(&self, cx: &mut Context<Self>) {
        for (at, field) in &self.fields {
            field.shape.set_bad(self.mistakes.is_bad(at), cx);
        }
    }

    /// Takes what a field tells.
    pub(super) fn heard(&mut self, at: &str, event: FormFieldEvent, cx: &mut Context<Self>) {
        let Some(text) = self.fields.get(at).map(|field| field.shape.text(cx)) else {
            return;
        };
        match event {
            FormFieldEvent::Changed => {
                if let Some(words) = self.written.words(at)
                    && *words != text
                {
                    *words = text;
                    self.mistakes.typed(at);
                    self.changed(cx);
                }
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(at, !text.trim().is_empty()),
            FormFieldEvent::Removed => self.remove(at, cx),
            FormFieldEvent::VariableWanted => {}
        }
        self.mark(cx);
        cx.notify();
    }

    /// Writes the words of the message into its fields again, after something in front of
    /// them was taken away, and forgets the fields that have no words any more.
    pub(super) fn fill_again(&mut self, cx: &mut Context<Self>) {
        let written = &mut self.written;
        self.fields.retain(|at, field| {
            let words = written.words(at);
            if let Some(words) = &words {
                field.shape.set_text(words, cx);
            }
            words.is_some()
        });
        self.changed(cx);
    }

    /// Says that something didn't work.
    pub(super) fn failed(&mut self, cx: &mut Context<Self>) {
        self.refused = vec![did_not_work()];
        cx.notify();
    }

    /// Whether nothing is missing, and the workspace has all the files.
    fn can_send(&mut self, cx: &App) -> bool {
        let uploads = self.uploads.read(cx);
        let files = self.written.files();
        let mut files = files.iter().filter_map(|file| file.as_ref());
        let here = files.all(|file| uploads.has(file));
        let free = self.sending.is_none() && self.to.is_some();
        let whole = !self.written.lacks_product() && !stops(&self.written.mistakes());
        free && here && whole
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if !self.can_send(cx) {
            return;
        }
        let (Some(store), Some(to)) = (self.frame.store(), &self.to) else {
            return;
        };
        let message = SendMessage {
            to: to.chat.id.clone(),
            from: Some(to.chat.number.clone()),
            reply_to: self.answers.clone(),
            ..self.written.outgoing()
        };
        let sent = run::<SendMessage>(store, &message, cx);
        self.sending = Some(cx.spawn(async move |this, cx| {
            let refused = sent.await;
            this.update(cx, |this, cx| {
                this.sending = None;
                if refused.is_empty() {
                    cx.emit(Sent);
                    this.frame.close_dialog(cx);
                }
                this.refused = refused;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn phone(&mut self, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let uploads = self.uploads.read(cx);
        let files = self.written.files().into_iter().flatten();
        let mut pictures: Vec<(FileRef, ImageSource)> = files
            .filter_map(|file| Some((file.clone(), uploads.picture(file)?)))
            .collect();
        let goods = self.goods.as_ref();
        pictures.extend(
            goods
                .iter()
                .flat_map(|goods| goods.pictures(&self.written.content, cx)),
        );
        let business = self.to.as_ref().map(ToWhom::business_name);
        div()
            .flex_none()
            .w(px(292.0))
            .h_full()
            .pt(px(12.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .child(
                phone("say-phone", business.unwrap_or_default())
                    .catalog(goods.map(Goods::on_phone).unwrap_or_default())
                    .pictures(move |file| {
                        let mut pictures = pictures.iter();
                        let found = pictures.find(|(other, _)| other == file);
                        found.map(|(_, picture)| picture.clone())
                    })
                    .says([Said::from(self.written.finished())]),
            )
    }
}

impl PlaceView for SayDialog {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.sending.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for SayDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let wide = matches!(
            self.what,
            Say::List | Say::Cards | Say::Show(Show::SeveralProducts | Show::ProductCards)
        );
        let refused = self.refused.iter().map(|refusal| &refusal.why);
        let refused: Vec<Notice> = refused.map(|why| Notice::new(why.clone())).collect();
        let fields = self.draw_fields(window, cx);
        let form = div()
            .id("say-form")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pt(px(16.0))
            .px(px(20.0))
            .pb(px(20.0))
            .gap(px(16.0))
            .children(refused)
            .children(fields);
        let from = self.to.as_ref().map(|to| {
            let number = div().font_weight(FontWeight::SEMIBOLD);
            div()
                .flex()
                .flex_1()
                .gap(px(4.0))
                .text_color(colors.soft)
                .child("From")
                .child(number.child(to.chat.number.clone()))
        });
        let can_send = self.can_send(cx);
        let frame = self.frame.clone();
        let cancel = self.frame.clone();
        Dialog::new(self.what.name(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
        .size(if wide { 860.0 } else { 680.0 }, 640.0)
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(form)
                .child(self.phone(cx)),
        )
        .footer(from.unwrap_or_else(|| div().flex_1()))
        .footer(
            Button::new("say-cancel", "Cancel")
                .plain()
                .on_click(move |_, _, cx| cancel.close_dialog(cx)),
        )
        .footer(
            Button::new("say-send", "Send")
                .working(self.sending.is_some())
                .disabled(!can_send)
                .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
        )
    }
}
