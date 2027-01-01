//! What a chat consists of, in the order of time.

use blank_protocol::whatsapp::Call;
use gpui::SharedString;

use super::{ChatMessage, call::is_ours};

/// One row of a chat.
#[derive(Clone, PartialEq)]
pub enum ChatItem {
    Message(Box<ChatMessage>),
    Call(Box<Call>),
}

impl ChatItem {
    pub fn id(&self) -> SharedString {
        match self {
            Self::Message(message) => message.id.clone(),
            Self::Call(call) => call.id.clone().into(),
        }
    }

    /// When, in seconds since 1970.
    pub fn at(&self) -> i64 {
        match self {
            Self::Message(message) => message.at,
            Self::Call(call) => call.at,
        }
    }

    /// The business sent the message or made the call.
    pub fn mine(&self) -> bool {
        match self {
            Self::Message(message) => message.mine,
            Self::Call(call) => is_ours(call.kind),
        }
    }

    pub fn message(&self) -> Option<&ChatMessage> {
        match self {
            Self::Message(message) => Some(message),
            Self::Call(_) => None,
        }
    }
}
