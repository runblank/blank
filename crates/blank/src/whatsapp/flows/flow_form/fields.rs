//! The fields for words in the form. The flow is what counts: each time the form is drawn, a
//! field that says something else takes the words of the flow.

use gpui::{Context, Entity, SharedString, Window, prelude::*};

use super::{
    FlowForm,
    words::{read, write},
};
use crate::whatsapp::{
    parts::{FormCell, FormFieldEvent, FormText},
    template_form::fields::Field,
};

impl FlowForm {
    /// The field of one line for the words at `at`, made by `make` when it is new.
    pub(super) fn line(
        &mut self,
        at: &str,
        make: impl FnOnce(&mut Window, &mut Context<FormText>) -> FormText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormText> {
        let known = self.fields.get(at).and_then(|(field, _)| match field {
            Field::Line(line) => Some(line.clone()),
            Field::Area(_) => None,
        });
        let line = known.unwrap_or_else(|| {
            let line = cx.new(|cx| make(window, cx));
            let name = at.to_string();
            let heard = cx.subscribe(&line, move |this, _, event, cx| {
                this.field_said(&name, *event, cx);
            });
            let field = Field::Line(line.clone());
            self.fields.insert(at.to_string(), (field, heard));
            line
        });
        self.show_field(at, cx);
        line
    }

    fn show_field(&self, at: &str, cx: &mut Context<Self>) {
        let words = read(&self.flow, at);
        if let Some(((field, _), words)) = self.fields.get(at).zip(words) {
            field.show(&words, self.mistakes.is_bad(at), cx);
        }
    }

    fn field_said(&mut self, at: &str, event: FormFieldEvent, cx: &mut Context<Self>) {
        let Some((field, _)) = self.fields.get(at) else {
            return;
        };
        let words = field.text(cx);
        match event {
            FormFieldEvent::Changed => {
                // The field only took over what the flow says.
                if read(&self.flow, at).is_none_or(|known| known == words) {
                    return;
                }
                write(&mut self.flow, at, words);
                self.mistakes.typed(at);
                self.changed(cx);
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(at, !words.is_empty()),
            FormFieldEvent::Removed | FormFieldEvent::VariableWanted => {}
        }
        cx.notify();
    }

    /// A cell for the field at `at`, with what is wrong in it.
    pub(super) fn cell(&self, label: impl Into<SharedString>, at: &str) -> FormCell {
        let warned = self.warned.iter();
        let warned = warned.filter(|warned| warned.at.as_deref() == Some(at));
        FormCell::new(label)
            .mistakes(self.mistakes.at(at).into_iter().chain(warned))
            .grave_warnings()
    }
}
