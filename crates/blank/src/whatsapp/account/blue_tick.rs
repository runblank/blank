//! Asking Meta for the blue tick.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The blue tick of one number.
pub struct BlueTick;

impl BlueTick {
    pub fn new(_number: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for BlueTick {}

impl Render for BlueTick {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
