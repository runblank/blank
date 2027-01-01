//! Making and changing a flow.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The form of a flow.
pub struct FlowForm;

impl FlowForm {
    pub fn new(_flow: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }

    /// The form of a new flow that starts as the flow of this name.
    pub fn copy(_flow: &str, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for FlowForm {}

impl Render for FlowForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
