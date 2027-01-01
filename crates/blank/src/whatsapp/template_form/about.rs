//! What a template is: its name, its language, its kind, and how long Meta tries
//! to deliver it.

use blank_ui::{PickChoice, PickList};
use blank_whatsapp::{
    LANGUAGES,
    rules::template::{LONGEST_NAME, latest_delivery, settle},
};
use gpui::{Context, Div, Entity, IntoElement, Window, prelude::*};

use super::{TemplateForm, fields::Offer, special};
use crate::whatsapp::{
    TemplateStart,
    parts::{FormCell, FormText, form_section},
};

/// A name holds only small letters, numbers and lines.
pub fn name_letter(letter: char) -> char {
    match letter.to_ascii_lowercase() {
        letter if letter.is_ascii_alphanumeric() => letter,
        _ => '_',
    }
}

impl TemplateForm {
    /// The first section of the form.
    pub(super) fn about(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let name = self.line(
            "name",
            |window, cx| {
                FormText::with_input(window, cx, |input| {
                    input
                        .with_max_length(LONGEST_NAME)
                        .with_letters(name_letter)
                })
                .count_to(LONGEST_NAME)
            },
            window,
            cx,
        );
        let old = matches!(self.start, TemplateStart::Edit(_));
        name.update(cx, |name, cx| name.set_disabled(old, cx));
        let language = self.pick(
            "language",
            Offer::new(
                LANGUAGES.map(|(name, _)| PickChoice::new(name, name)),
                self.template.language.clone(),
            ),
            |this, key, cx| {
                this.template.language = key.to_string();
                this.changed(cx);
            },
            window,
            cx,
        );
        let kind = self.kind_field(window, cx);
        for list in [&language, &kind] {
            list.update(cx, |list, cx| list.set_disabled(old, cx));
        }
        form_section(true, cx)
            .child(self.cell("Template name", "name", cx).child(name))
            .child(FormCell::new("Language").child(language))
            .child(FormCell::new("Type").child(kind))
            .child(
                FormCell::new("Stop trying to deliver after")
                    .child(self.delivery_field(window, cx)),
            )
    }

    fn kind_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<PickList> {
        let shown = self.template.kind.name();
        let kinds = special::kinds(self.template.category);
        let mut names: Vec<&str> = kinds.iter().map(|kind| kind.name()).collect();
        if !names.contains(&shown) {
            names.push(shown);
        }
        let choices = names.into_iter().map(|name| PickChoice::new(name, name));
        self.pick(
            "kind",
            Offer::new(choices, shown),
            |this, key, cx| {
                let kinds = special::kinds(this.template.category);
                let taken = kinds.into_iter().find(|kind| kind.name() == key);
                if let Some(kind) = taken
                    && kind.name() != this.template.kind.name()
                {
                    this.template.kind = kind;
                    settle(&mut this.template);
                    this.changed(cx);
                }
            },
            window,
            cx,
        )
    }

    fn delivery_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let times = latest_delivery(self.template.category);
        let usual = times.first().map_or(0, |(seconds, _)| *seconds);
        let chosen = self.template.deliver_within.unwrap_or(usual);
        let choices = times
            .iter()
            .map(|(seconds, words)| PickChoice::new(seconds.to_string(), *words));
        self.pick(
            "deliver_within",
            Offer::new(choices, chosen.to_string()),
            |this, key, cx| {
                let times = latest_delivery(this.template.category);
                let usual = times.first().map(|(seconds, _)| *seconds);
                this.template.deliver_within =
                    key.parse().ok().filter(|taken| Some(*taken) != usual);
                this.changed(cx);
            },
            window,
            cx,
        )
    }
}
