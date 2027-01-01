//! One group of templates beside all groups.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one group.
pub struct TemplateGroup {
    name: String,
    frame: Frame,
}

impl TemplateGroup {
    pub fn new(name: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { name, frame }
    }
}

impl PlaceView for TemplateGroup {}

impl Render for TemplateGroup {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.name.clone(), move |_, cx| frame.close_side(cx))
    }
}
