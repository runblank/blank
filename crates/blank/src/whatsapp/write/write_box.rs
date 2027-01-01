//! The box under a chat, where a message is written.

use blank_protocol::whatsapp::Chat;
use gpui::{Context, Empty, IntoElement, Render, SharedString, Window};

use crate::whatsapp::{Frame, Somebody, chats::Quoted};

/// The box under the open chat. Chats holds one and tells it which chat is open.
pub struct WriteBox {
    /// The open chat, once it was read.
    pub chat: Option<Chat>,
    /// Who to write to when there is no chat with them yet.
    pub new: Option<Somebody>,
    /// The message that is answered: its id, and what stands over the box for it.
    pub answers: Option<(SharedString, Quoted)>,
}

impl WriteBox {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            chat: None,
            new: None,
            answers: None,
        }
    }

    /// Takes the chat that is open, each time it was read, or somebody to write to for the
    /// first time. Neither while another chat is on its way.
    pub fn set_chat(&mut self, chat: Option<Chat>, new: Option<Somebody>, cx: &mut Context<Self>) {
        let id = |chat: &Option<Chat>| chat.as_ref().map(|chat| chat.id.clone());
        if id(&self.chat) != id(&chat) {
            self.answers = None;
        }
        self.chat = chat;
        self.new = new;
        cx.notify();
    }

    /// Answers a message of the open chat.
    pub fn answer(&mut self, message: SharedString, quoted: Quoted, cx: &mut Context<Self>) {
        self.answers = Some((message, quoted));
        cx.notify();
    }
}

impl Render for WriteBox {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
