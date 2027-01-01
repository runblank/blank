//! One sign-up link beside the list.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one sign-up link.
pub struct SignUpPanel {
    name: String,
    frame: Frame,
}

impl SignUpPanel {
    pub fn new(name: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { name, frame }
    }
}

impl PlaceView for SignUpPanel {}

impl Render for SignUpPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.name.clone(), move |_, cx| frame.close_side(cx))
    }
}
