//! One product beside the list.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one product.
pub struct ProductPanel {
    code: String,
    frame: Frame,
}

impl ProductPanel {
    pub fn new(code: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { code, frame }
    }
}

impl PlaceView for ProductPanel {}

impl Render for ProductPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.code.clone(), move |_, cx| frame.close_side(cx))
    }
}
