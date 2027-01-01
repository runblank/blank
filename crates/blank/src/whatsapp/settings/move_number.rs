//! Taking a number off the phone, so that it is only in Blank.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The steps that move one number.
pub struct MoveNumber;

impl MoveNumber {
    pub fn new(_number: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for MoveNumber {}

impl Render for MoveNumber {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
