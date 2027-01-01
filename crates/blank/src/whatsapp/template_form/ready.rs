//! One ready template beside the library.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one ready template.
pub struct ReadyTemplate {
    name: String,
    frame: Frame,
}

impl ReadyTemplate {
    pub fn new(name: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { name, frame }
    }
}

impl PlaceView for ReadyTemplate {}

impl Render for ReadyTemplate {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.name.clone(), move |_, cx| frame.close_side(cx))
    }
}
