use blank_whatsapp::Content;
use gpui::AnyElement;

use super::{Formatted, Zoom, bubble::Bubble};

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
        _ => return Vec::new(),
    };
    vec![bubble.draw()]
}
