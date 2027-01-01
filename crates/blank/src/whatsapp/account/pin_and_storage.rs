//! A number's PIN, and where Meta keeps its messages.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The PIN and storage of one number.
pub struct PinAndStorage;

impl PinAndStorage {
    pub fn new(_number: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for PinAndStorage {}

impl Render for PinAndStorage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
