//! A list of short questions in a form, which a customer taps instead of writing.

use blank_ui::{Button, icons};
use blank_whatsapp::rules::links::{LONGEST_QUESTION, MOST_QUESTIONS};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Window, div, prelude::*, px,
};

use crate::whatsapp::parts::{FormFieldEvent, FormText};

/// The fields of the questions, with a cross in each and "Add question" under them. It tells
/// what its fields tell.
pub struct Questions {
    rows: Vec<(Entity<FormText>, Subscription)>,
}

impl EventEmitter<FormFieldEvent> for Questions {}

impl Questions {
    pub fn new(questions: &[String], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { rows: Vec::new() };
        for question in questions {
            this.add(question, window, cx);
        }
        this
    }

    fn add(
        &mut self,
        question: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormText> {
        let field = cx.new(|cx| {
            let mut field = FormText::counted(LONGEST_QUESTION, window, cx);
            field.set_text(question, cx);
            field.set_cross(true, cx);
            field
        });
        let heard = cx.subscribe(&field, |this, field, event, cx| {
            let event = match event {
                FormFieldEvent::Removed => {
                    this.rows.retain(|(row, _)| *row != field);
                    FormFieldEvent::Changed
                }
                event => *event,
            };
            cx.emit(event);
            cx.notify();
        });
        self.rows.push((field.clone(), heard));
        field
    }

    /// What stands in the fields, without the empty ones.
    pub fn written(&self, cx: &App) -> Vec<String> {
        let rows = self.rows.iter();
        let written = rows.map(|(row, _)| row.read(cx).text(cx).trim().to_string());
        written.filter(|question| !question.is_empty()).collect()
    }

    /// Marks the fields red.
    pub fn set_bad(&self, bad: bool, cx: &mut Context<Self>) {
        for (row, _) in &self.rows {
            row.update(cx, |row, cx| row.set_bad(bad, cx));
        }
    }

    /// What holds the keyboard in the first question.
    pub fn first(&self, cx: &App) -> Option<FocusHandle> {
        self.rows.first().map(|(row, _)| row.focus_handle(cx))
    }
}

/// The quiet button under a list of fields that adds one more.
pub fn add_button(id: &'static str, words: &'static str) -> Button {
    Button::new(id, words).quiet().soft().icon(icons::PLUS)
}

impl Render for Questions {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let add = add_button("add-question", "Add question").on_click(cx.listener(
            |this, _, window, cx| {
                let field = this.add("", window, cx);
                window.focus(&field.focus_handle(cx), cx);
                cx.notify();
            },
        ));
        let more = self.rows.len() < MOST_QUESTIONS;
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(self.rows.iter().map(|(row, _)| row.clone()))
            .when(more, |this| {
                this.child(div().flex().ml(px(-8.0)).child(add))
            })
    }
}
