//! One message as the chat shows it, and how it is drawn.

use blank_whatsapp::{Content, Reaction};
use gpui::SharedString;

use super::{Quoted, Tick};
use crate::whatsapp::parts::When;

/// One message of a chat, ready to be drawn.
#[derive(Clone, PartialEq)]
pub struct ChatMessage {
    pub id: SharedString,
    /// The business sent it.
    pub mine: bool,
    /// Who of the team sent it, or the campaign it belongs to.
    pub by: SharedString,
    /// When, in seconds since 1970.
    pub at: i64,
    pub edited: bool,
    pub content: Content,
    /// The message it answers.
    pub quoted: Option<Quoted>,
    pub reactions: Vec<Reaction>,
    /// How far a message of the business came.
    pub way: Way,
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

    /// Its words on one line, for the answer to it.
    pub fn in_short(&self) -> SharedString {
        let words = match &self.content {
            Content::Text { text }
            | Content::Buttons { text, .. }
            | Content::List { text, .. }
            | Content::Link { text, .. }
            | Content::CallButton { text, .. }
            | Content::Cards { text, .. }
            | Content::AskFor { text, .. }
            | Content::Flow { text, .. }
            | Content::Answer { text, .. } => text.clone(),
            Content::Photo { text, .. } | Content::Video { text, .. } if !text.is_empty() => {
                text.clone()
            }
            Content::Template(sent) => sent.body.clone(),
            Content::Video { .. } => "Video".to_string(),
            Content::Sticker { .. } => "Sticker".to_string(),
            Content::Voice { .. } => "Voice message".to_string(),
            Content::Location(_) => "Location".to_string(),
            Content::Document { file, text } if text.is_empty() => file.name.clone(),
            Content::Document { text, .. } => text.clone(),
            Content::Contact(person) => person.name.clone(),
            Content::FlowAnswer(filled) => filled.flow.clone(),
            _ => "Photo".to_string(),
        };
        words
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .into()
    }
}
