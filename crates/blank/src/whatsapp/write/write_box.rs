//! The box under a chat, where a message is written.

use blank_protocol::whatsapp::Chat;
use gpui::{Context, SharedString};

use crate::{
    cloud_file::now_secs,
    whatsapp::{Frame, Somebody, chats::Quoted},
};

/// The box under the open chat. Chats holds one and tells it which chat is open.
pub struct WriteBox {
    pub(super) frame: Frame,
    /// The open chat, once it was read.
    pub(super) chat: Option<Chat>,
    /// Who to write to when there is no chat with them yet.
    pub(super) new: Option<Somebody>,
}

impl WriteBox {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            chat: None,
            new: None,
        }
    }

    /// Takes the chat that is open, each time it was read, or somebody to write to for the
    /// first time. Neither while another chat is on its way.
    pub fn set_chat(&mut self, chat: Option<Chat>, new: Option<Somebody>, cx: &mut Context<Self>) {
        self.chat = chat;
        self.new = new;
        cx.notify();
    }

    /// Answers a message of the open chat.
    pub fn answer(&mut self, _message: SharedString, _quoted: Quoted, _: &mut Context<Self>) {}

    /// What a function takes as the one it writes to.
    pub(super) fn to(&self) -> Option<String> {
        let new = self.new.as_ref().map(|new| new.phone.clone());
        self.chat.as_ref().map(|chat| chat.id.clone()).or(new)
    }

    /// The name of the number the chat is on.
    pub(super) fn from(&self) -> String {
        let new = self.new.as_ref().map(|new| new.number.clone());
        let chat = self.chat.as_ref().map(|chat| chat.number.clone());
        chat.or(new).unwrap_or_default()
    }

    /// Whether anything can be written now.
    pub(super) fn is_open(&self) -> bool {
        let until = self.chat.as_ref().and_then(|chat| chat.can_write_until);
        until.is_some_and(|until| until > now_secs() as i64)
    }
}
