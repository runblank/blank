//! The people a campaign did not reach, in place of all chats.

use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use super::new_chat_button;
use crate::whatsapp::{Frame, PlaceView};

/// The people one campaign did not reach for one reason, each with their chat.
pub struct MissedView {
    frame: Frame,
}

impl MissedView {
    pub fn new(_campaign: String, _why: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
    }
}

impl PlaceView for MissedView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![new_chat_button(&self.frame)]
    }
}

impl Render for MissedView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
