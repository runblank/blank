//! What a message holds, from Meta's shape into Blank's.

use serde_json::Value;

use super::{Said, text, written};
use crate::Content;

/// Reads what a message of this kind holds. A kind Blank doesn't know, or one that isn't as
/// Meta describes it, is shown as not supported.
pub(super) fn read(kind: &str, inside: &Value) -> Vec<Said> {
    let said = |content, file, known| Said::Message {
        content,
        file,
        known,
    };
    // Meta says so itself, or leaves the file out because it is too old.
    if matches!(kind, "unsupported" | "media_placeholder") {
        return vec![said(Content::Unsupported, None, true)];
    }
    vec![match one(kind, inside) {
        Some((content, file)) => said(content, file, true),
        None => said(Content::Unsupported, None, false),
    }]
}

/// A message, and Meta's id of the file in it.
fn one(kind: &str, inside: &Value) -> Option<(Content, Option<String>)> {
    let content = match kind {
        "text" => Content::Text {
            text: text(&inside["body"])?.to_string(),
        },
        "button" => tapped(&inside["text"], &Value::Null)?,
        _ => return None,
    };
    Some((content, None))
}

fn tapped(words: &Value, note: &Value) -> Option<Content> {
    Some(Content::Answer {
        text: text(words)?.to_string(),
        note: written(note),
        to: None,
    })
}
