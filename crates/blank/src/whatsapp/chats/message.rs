//! One message as the chat shows it, and how it is drawn.

use blank_protocol::whatsapp::WebPage;
use blank_whatsapp::{CallAnswer, Content, Reaction};
use gpui::SharedString;

use super::{Quoted, Tick};
use crate::whatsapp::{parts::When, payments::order::OrderNow};

/// One message of a chat, ready to be drawn.
#[derive(Clone, PartialEq)]
pub struct ChatMessage {
    pub id: SharedString,
    /// The business sent it.
    pub mine: bool,
    /// Who wrote it, in a group. Empty elsewhere and for what the business sent.
    pub who: SharedString,
    /// Who of the team sent it, or the campaign it belongs to.
    pub by: SharedString,
    /// When, in seconds since 1970.
    pub at: i64,
    pub edited: bool,
    pub content: Content,
    /// The words of a voice message, once they are known.
    pub transcript: Option<SharedString>,
    /// The message it answers.
    pub quoted: Option<Quoted>,
    pub reactions: Vec<Reaction>,
    /// How a template that asks whether the business may call was answered.
    pub call_answer: Option<CallAnswer>,
    /// How the order stands that it asks to be paid.
    pub order: Option<OrderNow>,
    /// The web page behind the first link of what the business sent.
    pub page: Option<WebPage>,
    /// What was left out of a message that went out without it.
    pub note: Option<SharedString>,
    /// How far a message of the business came.
    pub way: Way,
    /// Whom it reached, in a group.
    pub reached: Option<Reached>,
}

/// The people of a group who read a message of the business, and the others who have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub read: SharedString,
    pub delivered: SharedString,
}

/// How far a message of the business came, and when.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    pub sent: Option<i64>,
    pub delivered: Option<i64>,
    pub read: Option<i64>,
    /// When a voice message was played.
    pub played: Option<i64>,
    pub wrong: Option<Wrong>,
}

/// Why a message didn't arrive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub words: SharedString,
    /// The button that tries again.
    pub again: Option<SharedString>,
    /// When it can be sent again, while it can't.
    pub later: Option<SharedString>,
    /// It never left Blank, so no time stands under it.
    pub never_left: bool,
}

impl ChatMessage {
    /// The line under the message: who and when.
    pub fn time(&self) -> String {
        if self
            .way
            .wrong
            .as_ref()
            .is_some_and(|wrong| wrong.never_left)
        {
            return String::new();
        }
        let time = When::at(self.at).time();
        if !self.by.is_empty() {
            format!("{}, {time}", self.by)
        } else if self.edited {
            format!("Edited, {time}")
        } else {
            time
        }
    }

    pub fn tick(&self) -> Option<Tick> {
        if self.way.wrong.is_some() {
            None
        } else if self.way.read.is_some() {
            Some(Tick::Read)
        } else if self.way.delivered.is_some() {
            Some(Tick::Delivered)
        } else {
            self.way.sent.map(|_| Tick::Sent)
        }
    }

    /// How the question whether the business may call was answered. Nobody can answer one
    /// that didn't arrive.
    pub fn call_answer(&self) -> Option<CallAnswer> {
        let answer = match &self.content {
            Content::CallPermission { answer, .. } => Some(*answer),
            _ => self.call_answer,
        };
        answer.filter(|_| self.way.wrong.is_none())
    }

    /// The reactions on it, each once.
    pub fn reaction(&self) -> Option<SharedString> {
        let mut shown: Vec<&str> = Vec::new();
        for reaction in &self.reactions {
            if !shown.contains(&reaction.emoji.as_str()) {
                shown.push(&reaction.emoji);
            }
        }
        (!shown.is_empty()).then(|| shown.concat().into())
    }

    /// The reaction of the business.
    pub fn our_reaction(&self) -> Option<&str> {
        let ours = self.reactions.iter().find(|one| !one.from_customer);
        ours.map(|one| one.emoji.as_str())
    }

    /// Whether it can be answered and reacted to: not when there is nothing to see any more.
    pub fn is_here(&self) -> bool {
        !matches!(self.content, Content::Deleted | Content::Unsupported)
    }
}
