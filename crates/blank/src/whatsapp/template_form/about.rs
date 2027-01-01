//! What a template is: its name, its language, its kind, and how long Meta tries
//! to deliver it.

use blank_whatsapp::rules::template::LONGEST_NAME;
use gpui::{Context, Div, Window, prelude::*};

use super::TemplateForm;
use crate::whatsapp::{
    TemplateStart,
    parts::{FormText, form_section},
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
        form_section(true, cx).child(self.cell("Template name", "name", cx).child(name))
    }
}
