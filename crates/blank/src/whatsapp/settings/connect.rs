//! Connecting a number, in the browser and back.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The steps that connect a number.
pub struct ConnectView;

impl ConnectView {
    pub fn new(_again: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for ConnectView {}

impl Render for ConnectView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
