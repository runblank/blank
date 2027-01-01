//! The people a campaign did not reach, in place of all chats.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The people one campaign did not reach for one reason, each with their chat.
pub struct MissedView;

impl MissedView {
    pub fn new(_campaign: String, _why: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for MissedView {}

impl Render for MissedView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
