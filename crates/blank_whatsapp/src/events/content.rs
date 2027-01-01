//! What a message holds, from Meta's shape into Blank's.

use serde_json::Value;

use super::{Said, text, written};
use crate::{Contact, Content, FileRef, Location};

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
    if kind == "contacts" {
        let people: Option<Vec<Contact>> = inside
            .as_array()
            .and_then(|people| people.iter().map(contact).collect());
        if let Some(people) = people.filter(|people| !people.is_empty()) {
            let all = people.into_iter().map(Content::Contact);
            return all.map(|content| said(content, None, true)).collect();
        }
    }
    vec![match one(kind, inside) {
        Some((content, file)) => said(content, file, true),
        None => said(Content::Unsupported, None, false),
    }]
}

/// A message, and Meta's id of the file in it.
fn one(kind: &str, inside: &Value) -> Option<(Content, Option<String>)> {
    if let Some(file) = file(kind, inside) {
        let words = written(&inside["caption"]);
        let id = text(&inside["id"])?.to_string();
        let content = match kind {
            "image" => Content::Photo { file, text: words },
            "video" => Content::Video { file, text: words },
            "sticker" => Content::Sticker { file },
            "audio" if inside["voice"] == true || file.mime.starts_with("audio/ogg") => {
                Content::Voice { file, seconds: 0 }
            }
            _ => Content::Document { file, text: words },
        };
        return Some((content, Some(id)));
    }
    let content = match kind {
        "text" => Content::Text {
            text: text(&inside["body"])?.to_string(),
        },
        "location" => Content::Location(Location {
            name: written(&inside["name"]),
            address: written(&inside["address"]),
            latitude: inside["latitude"].as_f64()?,
            longitude: inside["longitude"].as_f64()?,
        }),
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

/// The file of a message, without the place where it will lie. Missing when this kind of
/// message has none.
fn file(kind: &str, inside: &Value) -> Option<FileRef> {
    let name = match kind {
        "image" => "photo",
        "video" => "video",
        "audio" if inside["voice"] == true => "voice",
        "audio" => "audio",
        "sticker" => "sticker",
        "document" => "document",
        _ => return None,
    };
    let mime = written(&inside["mime_type"]);
    Some(FileRef {
        name: match text(&inside["filename"]) {
            Some(given) => given.to_string(),
            None => format!("{name}{}", ending(&mime)),
        },
        mime,
        ..FileRef::default()
    })
}

/// How the name of a file ends that came without one.
fn ending(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        "image/webp" => ".webp",
        "video/mp4" => ".mp4",
        "video/3gpp" => ".3gp",
        "audio/ogg" => ".ogg",
        "audio/mpeg" => ".mp3",
        "audio/mp4" => ".m4a",
        "audio/aac" => ".aac",
        "audio/amr" => ".amr",
        "application/pdf" => ".pdf",
        _ => "",
    }
}

fn contact(person: &Value) -> Option<Contact> {
    let phone = &person["phones"][0];
    Some(Contact {
        name: text(&person["name"]["formatted_name"])?.to_string(),
        phone: text(&phone["phone"])
            .map(str::to_string)
            .or_else(|| text(&phone["wa_id"]).map(|digits| format!("+{digits}")))
            .unwrap_or_default(),
        email: written(&person["emails"][0]["email"]),
        company: written(&person["org"]["company"]),
    })
}
