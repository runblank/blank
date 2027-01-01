//! The messages with more than words in them, each in a window with the phone beside it.

use std::collections::BTreeMap;

use blank_theme::ActiveTheme;
use blank_ui::{Button, whatsapp::Said};
use gpui::{
    App, Context, Div, FocusHandle, FontWeight, IntoElement, Render, Task, Window, div, prelude::*,
    px,
};

use super::{fields::Field, to_whom::ToWhom, written::Written};
use crate::whatsapp::{
    Frame, PlaceView, Say,
    parts::{Dialog, FormFieldEvent, Mistakes, phone},
};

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
    reading: Option<Task<()>>,
}

impl SayDialog {
    pub fn new(chat: String, what: Say, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            what,
            chat,
            frame,
            focus: cx.focus_handle(),
            to: None,
            written: Written::new(what),
            mistakes: Mistakes::default(),
            fields: BTreeMap::new(),
            reading: None,
        };
        this.mistakes.set(this.written.mistakes());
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
                cx.notify();
            })
            .ok();
        }));
    }

    /// Something in the message changed.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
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
            FormFieldEvent::Removed | FormFieldEvent::VariableWanted => {}
        }
        self.mark(cx);
        cx.notify();
    }

    fn phone(&self, cx: &App) -> Div {
        let colors = cx.theme().colors;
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
                    .says([Said::from(self.written.finished())]),
            )
    }
}

impl PlaceView for SayDialog {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for SayDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let wide = matches!(self.what, Say::List | Say::Cards);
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
    }
}
