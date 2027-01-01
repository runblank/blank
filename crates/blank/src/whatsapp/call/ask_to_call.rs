//! Asking somebody whether they may be called.

use blank_theme::ActiveTheme;
use blank_ui::{Button, whatsapp::Said};
use blank_whatsapp::{
    AskToCall as Ask, CallAnswer, Content, Refusal, rules::message::LONGEST_BODY,
};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, IntoElement, Render,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use super::name;
use crate::whatsapp::{
    Frame, PlaceView,
    frame::first_why,
    parts::{Dialog, FormArea, FormCell, FormFieldEvent, Notice, phone},
    write::{
        send::run,
        to_whom::{ToWhom, once_known},
    },
};

/// The window that asks to call one person.
pub struct AskToCall {
    frame: Frame,
    focus: FocusHandle,
    chat: String,
    to: Option<ToWhom>,
    /// What is written before the question.
    words: Option<(Entity<FormArea>, Subscription)>,
    /// What stood in the way when it was sent.
    refused: Vec<Refusal>,
    known: Option<Subscription>,
    reading: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl AskToCall {
    pub fn new(chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            chat,
            to: None,
            words: None,
            refused: Vec::new(),
            known: None,
            reading: None,
            sending: None,
        };
        this.known = once_known(this.frame.store().cloned(), &mut this, cx, Self::read);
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
                cx.notify();
            })
            .ok();
        }));
    }

    fn text(&self, cx: &App) -> String {
        let words = self.words.as_ref();
        words.map_or_else(String::new, |(words, _)| {
            words.read(cx).text(cx).to_string()
        })
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let (Some(store), Some(to), None) = (self.frame.store(), &self.to, &self.sending) else {
            return;
        };
        let ask = Ask {
            to: to.chat.id.clone(),
            from: Some(to.chat.number.clone()),
            text: self.text(cx),
            template: None,
        };
        let sent = run::<Ask>(store, &ask, cx);
        self.sending = Some(cx.spawn(async move |this, cx| {
            let refused = sent.await;
            this.update(cx, |this, cx| {
                this.sending = None;
                if refused.is_empty() {
                    this.frame.close_dialog(cx);
                }
                this.refused = refused;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The field for the message, which gets the keys at first.
    fn field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<FormArea> {
        if let Some((words, _)) = &self.words {
            return words.clone();
        }
        let words = cx.new(|cx| FormArea::in_dialog(118.0, LONGEST_BODY, window, cx));
        let heard = cx.subscribe(&words, |this, _, event, cx| {
            if matches!(event, FormFieldEvent::Changed) {
                this.refused.clear();
                cx.notify();
            }
        });
        if self.focus.is_focused(window) {
            let focus = words.focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.words = Some((words.clone(), heard));
        words
    }

    /// The phone of the person, with the question on it.
    fn phone(&self, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let business = self.to.as_ref().map(ToWhom::business_name);
        let question = business.is_some().then(|| {
            Said::from(Content::CallPermission {
                text: self.text(cx),
                answer: CallAnswer::Waiting,
            })
        });
        div()
            .flex_none()
            .w(px(292.0))
            .h_full()
            .py(px(12.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .child(phone("ask-phone", business.unwrap_or_default()).says(question))
    }
}

impl PlaceView for AskToCall {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let words = self.words.as_ref();
        Some(words.map_or_else(|| self.focus.clone(), |(words, _)| words.focus_handle(cx)))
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

impl Render for AskToCall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self.field(window, cx);
        let chat = self.to.as_ref().map(|to| &to.chat);
        let person = chat.map(|chat| name(&chat.person, chat.phone.as_deref()));
        let title = format!("Ask to call {}", person.unwrap_or_default());
        let title = title.trim_end().to_string();
        let refused = self.refused.iter();
        let refused: Vec<Notice> = refused
            .map(|refusal| Notice::new(refusal.why.clone()))
            .collect();
        let form = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .py(px(16.0))
            .px(px(20.0))
            .gap(px(16.0))
            .children(refused)
            .child(FormCell::new("Message").quiet().optional().child(field));
        let from = chat.map(|chat| {
            let number = div().font_weight(FontWeight::SEMIBOLD);
            div()
                .flex()
                .gap(px(4.0))
                .text_color(cx.theme().colors.soft)
                .child("From")
                .child(number.child(chat.number.clone()))
        });
        let (frame, cancel) = (self.frame.clone(), self.frame.clone());
        Dialog::new(title, &self.focus, move |_, cx| frame.close_dialog(cx))
            .size(640.0, 614.0)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(form)
                    .child(self.phone(cx)),
            )
            .footer(div().flex_1().children(from))
            .footer(
                Button::new("ask-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| cancel.close_dialog(cx)),
            )
            .footer(
                Button::new("ask-send", "Send")
                    .working(self.sending.is_some())
                    .disabled(self.to.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
            )
    }
}
