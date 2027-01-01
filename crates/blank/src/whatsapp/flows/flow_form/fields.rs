//! The fields for words in the form. The flow is what counts: each time the form is drawn, a
//! field that says something else takes the words of the flow.

use gpui::{
    Bounds, Context, Entity, IntoElement, Pixels, SharedString, Window, canvas, prelude::*,
};

use super::{
    FlowForm,
    words::{in_rules, read, write},
};
use crate::whatsapp::{
    parts::{FormArea, FormCell, FormFieldEvent, FormText},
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

    /// The field of several lines for the words at `at`, made by `make` when it is new.
    pub(super) fn area(
        &mut self,
        at: &str,
        make: impl FnOnce(&mut Window, &mut Context<FormArea>) -> FormArea,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormArea> {
        let known = self.fields.get(at).and_then(|(field, _)| match field {
            Field::Area(area) => Some(area.clone()),
            Field::Line(_) => None,
        });
        let area = known.unwrap_or_else(|| {
            let area = cx.new(|cx| make(window, cx));
            let name = at.to_string();
            let heard = cx.subscribe(&area, move |this, _, event, cx| {
                this.field_said(&name, *event, cx);
            });
            let field = Field::Area(area.clone());
            self.fields.insert(at.to_string(), (field, heard));
            area
        });
        self.show_field(at, cx);
        area
    }

    fn show_field(&self, at: &str, cx: &mut Context<Self>) {
        let words = read(&self.flow, at);
        if let Some(((field, _), words)) = self.fields.get(at).zip(words) {
            field.show(&words, self.mistakes.is_bad(in_rules(at)), cx);
        }
    }

    fn field_said(&mut self, at: &str, event: FormFieldEvent, cx: &mut Context<Self>) {
        let Some((field, _)) = self.fields.get(at) else {
            return;
        };
        let words = field.text(cx);
        let name = in_rules(at);
        match event {
            FormFieldEvent::Changed => {
                // The field only took over what the flow says.
                if read(&self.flow, at).is_none_or(|known| known == words) {
                    return;
                }
                write(&mut self.flow, at, words);
                self.mistakes.typed(name);
                self.changed(cx);
            }
            FormFieldEvent::Paused => self.mistakes.paused(),
            FormFieldEvent::Left => self.mistakes.left(name, !words.is_empty()),
            FormFieldEvent::Removed => self.remove_option(at, cx),
            FormFieldEvent::VariableWanted => {}
        }
        cx.notify();
    }

    /// A cell for the field at `at`, with what is wrong in it. The form knows where it stands
    /// and can bring it into sight.
    pub(super) fn cell(&self, label: impl Into<SharedString>, at: &str) -> FormCell {
        let warned = self.warned.iter();
        let warned = warned.filter(|warned| warned.at.as_deref() == Some(at));
        FormCell::new(label)
            .mistakes(self.mistakes.at(at).into_iter().chain(warned))
            .grave_warnings()
            .child(self.place_mark(at))
    }

    /// Nothing to see: it remembers where in the window the field at `at` stands.
    pub(super) fn place_mark(&self, at: &str) -> impl IntoElement + use<> {
        let (places, at) = (self.places.clone(), at.to_string());
        canvas(
            move |bounds, _, _| {
                places.borrow_mut().insert(at, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Where the field at `at` was drawn last.
    pub(super) fn place(&self, at: &str) -> Option<Bounds<Pixels>> {
        self.places.borrow().get(at).copied()
    }

    /// Forgets the fields of the parts, when other parts stand in their places.
    pub(super) fn forget_parts(&mut self) {
        let of_a_part = |at: &str| at.contains(".parts.");
        self.fields.retain(|at, _| !of_a_part(at));
    }
}
