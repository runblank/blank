//! The messages with more than words in them, each in a window with the phone beside it.

use std::collections::BTreeMap;

use blank_ui::Button;
use gpui::{App, Context, FocusHandle, IntoElement, Render, Window, div, prelude::*, px};

use super::{fields::Field, written::Written};
use crate::whatsapp::{
    Frame, PlaceView, Say,
    parts::{Dialog, FormFieldEvent, Mistakes},
};

/// The window that writes one such message.
pub struct SayDialog {
    pub(super) what: Say,
    frame: Frame,
    focus: FocusHandle,
    pub(super) written: Written,
    pub(super) mistakes: Mistakes,
    /// The fields that were shown so far, by the name of what stands in them.
    pub(super) fields: BTreeMap<String, Field>,
}

impl SayDialog {
    pub fn new(_chat: String, what: Say, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            what,
            frame,
            focus: cx.focus_handle(),
            written: Written::new(what),
            mistakes: Mistakes::default(),
            fields: BTreeMap::new(),
        };
        this.mistakes.set(this.written.mistakes());
        this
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
}

impl PlaceView for SayDialog {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for SayDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let frame = self.frame.clone();
        let cancel = self.frame.clone();
        Dialog::new(self.what.name(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
        .size(if wide { 860.0 } else { 680.0 }, 640.0)
        .child(div().flex().flex_1().min_h_0().child(form))
        .footer(div().flex_1())
        .footer(
            Button::new("say-cancel", "Cancel")
                .plain()
                .on_click(move |_, _, cx| cancel.close_dialog(cx)),
        )
    }
}
