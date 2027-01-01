//! The Calls tab: every call, with search and filters.

pub mod call_settings;
pub mod phone_system;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All calls.
pub struct CallsView;

impl CallsView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for CallsView {}

impl Render for CallsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
