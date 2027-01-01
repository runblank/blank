//! The fields of a booking: where to join or to change it, and what stands under its details.

use blank_whatsapp::rules::{address::LONGEST_ADDRESS, template::LONGEST_NOTES};
use gpui::{Context, Div, Window, prelude::*};

use super::TemplateForm;
use crate::whatsapp::parts::{FormArea, form_section};

/// How high the field for the notes is.
const NOTES_HEIGHT: f32 = 128.0;

impl TemplateForm {
    /// The section of a booking.
    pub(super) fn booking(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (join, change) = ("Link to join or book", "Link to change or cancel");
        let join = self.kind_line(join, "kind.join", LONGEST_ADDRESS, window, cx);
        let change = self.kind_line(change, "kind.change", LONGEST_ADDRESS, window, cx);
        let notes = self.area(
            "kind.notes",
            |window, cx| FormArea::new(NOTES_HEIGHT, LONGEST_NOTES, window, cx),
            window,
            cx,
        );
        form_section(false, cx)
            .child(join.optional())
            .child(change.optional())
            .child(
                self.cell("Notes", "kind.notes", cx)
                    .columns(4)
                    .optional()
                    .child(notes),
            )
    }
}
