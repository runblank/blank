//! The box under a chat, where a message is written.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::Frame;

/// The box under the open chat. Chats holds one and tells it which chat is open.
pub struct WriteBox;

impl WriteBox {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for WriteBox {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
