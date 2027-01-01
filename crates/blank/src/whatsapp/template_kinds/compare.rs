//! Comparing two templates.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, TemplateKey};

/// Two templates side by side.
pub struct CompareTemplates;

impl CompareTemplates {
    pub fn new(
        _first: Option<TemplateKey>,
        _second: Option<TemplateKey>,
        _frame: Frame,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self
    }
}

impl PlaceView for CompareTemplates {}

impl Render for CompareTemplates {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
