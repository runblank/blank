//! The people a number has blocked.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All blocked people of one number.
pub struct BlockedView;

impl BlockedView {
    pub fn new(_number: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for BlockedView {}

impl Render for BlockedView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
