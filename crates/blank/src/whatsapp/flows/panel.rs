//! One flow beside the list.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one flow.
pub struct FlowPanel {
    flow: String,
    frame: Frame,
}

impl FlowPanel {
    pub fn new(flow: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { flow, frame }
    }
}

impl PlaceView for FlowPanel {}

impl Render for FlowPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.flow.clone(), move |_, cx| frame.close_side(cx))
    }
}
