//! The message of a template.

use blank_whatsapp::rules::template::most_body;
use gpui::{Context, Div, Window, prelude::*};

use super::TemplateForm;
use crate::whatsapp::parts::{FormArea, form_section};

/// How high the field for the message is.
const MESSAGE_HEIGHT: f32 = 128.0;
impl TemplateForm {
    /// The section with the message and what stands around it.
    pub(super) fn message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let most = most_body(&self.template.kind);
        let body = self.area(
            "body",
            |window, cx| FormArea::new(MESSAGE_HEIGHT, most, window, cx).with_signs(),
            window,
            cx,
        );
        body.update(cx, |body, cx| body.set_max(most, cx));
        form_section(false, cx).child(
            self.cell("Body", "body", cx)
                .columns(4)
                .grave_warnings()
                .child(body),
        )
    }
}
