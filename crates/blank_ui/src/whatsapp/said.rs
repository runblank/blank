use blank_whatsapp::{AskedFor, Content, Header};
use gpui::AnyElement;

use super::{
    Formatted, Zoom,
    bubble::{Bubble, button},
};
use crate::icons;

/// One thing in the chat of a phone.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A message from the business.
    Message(Content),
}

impl From<Content> for Said {
    fn from(content: Content) -> Self {
        Self::Message(content)
    }
}

impl Said {
    /// What stands in the chat for it, from top to bottom.
    pub(super) fn draw(&self, zoom: Zoom) -> Vec<AnyElement> {
        match self {
            Self::Message(content) => message(content, zoom),
        }
    }
}

/// A message from the business.
fn message(content: &Content, zoom: Zoom) -> Vec<AnyElement> {
    let bubble = Bubble::new(zoom);
    let bubble = match content {
        Content::Text { text } => bubble.text(&Formatted::new(text).with_links()),
        Content::Buttons {
            header,
            text,
            footer,
            buttons,
        } => {
            let bubble = top(bubble, header)
                .text(&Formatted::new(text))
                .footer(footer);
            buttons.iter().fold(bubble, |bubble, words| {
                bubble.button(button(Some(icons::REPLY), words, zoom))
            })
        }
        Content::List {
            header,
            text,
            footer,
            button: words,
            ..
        } => bubble
            .title(header)
            .text(&Formatted::new(text))
            .footer(footer)
            .button(button(Some(icons::LIST), words, zoom)),
        Content::Link {
            header,
            text,
            footer,
            label,
            ..
        } => top(bubble, header)
            .text(&Formatted::new(text))
            .footer(footer)
            .button(button(Some(icons::EXTERNAL_LINK), label, zoom)),
        Content::CallButton { text, label, .. } => bubble
            .text(&Formatted::new(text))
            .button(button(Some(icons::PHONE), label, zoom)),
        Content::AskFor { text, what } => {
            let (icon, words) = match what {
                AskedFor::Location => (Some(icons::MAP_PIN), "Send location"),
                AskedFor::Address => (None, "Provide address"),
                AskedFor::PhoneNumber => (Some(icons::CONTACT_ROUND), "Share Contact Info"),
            };
            bubble
                .text(&Formatted::new(text))
                .button(button(icon, words, zoom))
        }
        _ => return Vec::new(),
    };
    vec![bubble.draw()]
}

/// What stands at the top of a message.
fn top(bubble: Bubble, header: &Header) -> Bubble {
    match header {
        Header::Text { text } if text.is_empty() => bubble.title("Header"),
        Header::Text { text } => bubble.title(text),
        _ => bubble,
    }
}
