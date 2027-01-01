//! The Flows tab: every form people fill in inside WhatsApp.

pub mod flow_form;
pub mod panel;
pub mod send_flow;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All flows.
pub struct FlowsView;

impl FlowsView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for FlowsView {}

impl Render for FlowsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
