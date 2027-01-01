//! One link beside the list: its code and its address.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one link.
pub struct LinkPanel {
    name: String,
    frame: Frame,
}

impl LinkPanel {
    pub fn new(name: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { name, frame }
    }
}

impl PlaceView for LinkPanel {}

impl Render for LinkPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.name.clone(), move |_, cx| frame.close_side(cx))
    }
}
