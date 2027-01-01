//! The fields of the form. The template is what counts: each time the form is drawn, a field
//! that says something else takes the words of the template.

use gpui::{App, Context, Entity, SharedString, Window, prelude::*};

use super::{
    TemplateForm,
    words::{read, write},
};
use crate::whatsapp::parts::{FormCell, FormFieldEvent, FormText};

/// A field for words.
#[derive(Clone)]
pub enum Field {
    Line(Entity<FormText>),
}

impl Field {
    fn text(&self, cx: &App) -> String {
        match self {
            Self::Line(line) => line.read(cx).text(cx).to_string(),
        }
    }

    /// Shows `words`, and whether something in them is wrong.
    fn show(&self, words: &str, bad: bool, cx: &mut App) {
        let same = self.text(cx) == words;
        match self {
            Self::Line(line) => line.update(cx, |line, cx| {
                if !same {
                    line.set_text(words, cx);
                }
                line.set_bad(bad, cx);
            }),
        }
    }
}

impl TemplateForm {
    /// The field of one line for the words at `at`, made by `make` when it is new.
    pub(super) fn line(
        &mut self,
        at: &str,
        make: impl FnOnce(&mut Window, &mut Context<FormText>) -> FormText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormText> {
        let known = self.fields.get(at);
        let known = known.map(|(Field::Line(line), _)| line.clone());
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
        let words = read(&self.template, at);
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
                // The field only took over what the template says.
                if read(&self.template, at).is_none_or(|known| known == words) {
                    return;
                }
                write(&mut self.template, at, words);
                self.mistakes.typed(at);
                self.changed(cx);
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(at, !words.is_empty()),
            FormFieldEvent::VariableWanted | FormFieldEvent::Removed => {}
        }
        cx.notify();
    }

    /// A cell for the field at `at`, with what is wrong in it.
    pub(super) fn cell(
        &self,
        label: impl Into<SharedString>,
        at: &str,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let (this, place) = (cx.weak_entity(), at.to_string());
        FormCell::new(label)
            .mistakes(self.mistakes.at(at))
            .on_fix(move |fix, _, cx| {
                this.update(cx, |this, cx| this.put_right(&place, fix, cx))
                    .ok();
            })
    }
}
