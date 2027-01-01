//! The screen of a flow that is open: its title and its button.

use blank_whatsapp::rules::flow::{LONGEST_BUTTON, LONGEST_TITLE};
use gpui::{Context, Div, Window, prelude::*};

use super::{FlowForm, words::of_screen};
use crate::whatsapp::parts::{FormText, form_section};

impl FlowForm {
    /// The open screen.
    pub(super) fn screens(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (title, button) = ("title", "button");
        let mut words = |this: &mut Self, label, field, most, cx: &mut Context<Self>| {
            let at = of_screen(this.screen, field);
            let line = this.line(
                &at,
                |window, cx| FormText::counted(most, window, cx),
                window,
                cx,
            );
            this.cell(label, &at).child(line)
        };
        let title = words(self, "Screen title", title, LONGEST_TITLE, cx);
        let button = words(self, "Button", button, LONGEST_BUTTON, cx);
        form_section(false, cx).child(title).child(button)
    }
}
