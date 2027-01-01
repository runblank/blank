//! One ad greeting beside the list.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one ad greeting.
pub struct GreetingPanel {
    name: String,
    frame: Frame,
}

impl GreetingPanel {
    pub fn new(name: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { name, frame }
    }
}

impl PlaceView for GreetingPanel {}

impl Render for GreetingPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.name.clone(), move |_, cx| frame.close_side(cx))
    }
}
