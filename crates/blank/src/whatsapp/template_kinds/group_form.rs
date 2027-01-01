//! Making and changing a group of templates.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The form of a group.
pub struct TemplateGroupForm;

impl TemplateGroupForm {
    pub fn new(_group: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for TemplateGroupForm {}

impl Render for TemplateGroupForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
