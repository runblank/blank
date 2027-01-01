//! How one template did.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, TemplateKey};

/// The figures of one template.
pub struct TemplateResults;

impl TemplateResults {
    pub fn new(_template: TemplateKey, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for TemplateResults {}

impl Render for TemplateResults {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
