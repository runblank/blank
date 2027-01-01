//! Meta's library of ready templates.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All ready templates.
pub struct TemplateLibrary;

impl TemplateLibrary {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for TemplateLibrary {}

impl Render for TemplateLibrary {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
