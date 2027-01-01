//! The Flows tab: every form people fill in inside WhatsApp.

pub mod flow_form;
pub mod panel;
pub mod send_flow;

use blank_ui::icons;
use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView};

/// All flows.
pub struct FlowsView {
    frame: Frame,
}

impl FlowsView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
    }
}

impl PlaceView for FlowsView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.frame
                .opens("create-flow", "Create flow", Place::FlowForm { flow: None })
                .icon(icons::PLUS)
                .into_any_element(),
        ]
    }
}

impl Render for FlowsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
