//! Making and changing a template.

pub mod library;
pub mod ready;
pub mod use_ready;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, TemplateStart};

/// The form of a template.
pub struct TemplateForm;

impl TemplateForm {
    pub fn new(_start: TemplateStart, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for TemplateForm {}

impl Render for TemplateForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
