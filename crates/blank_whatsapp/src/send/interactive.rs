//! Messages with something to tap: answers, a list, a button, cards, a flow.

use serde_json::{Value, json};

use crate::{AskedFor, Card, Content, Header, ListSection};

use super::MetaIds;

/// The version of its flows that Meta wants to hear.
const FLOW_VERSION: &str = "3";

/// The only country in which Meta asks for an address.
const ASKS_ADDRESS_IN: &str = "IN";

/// What goes under `interactive`. Nothing when it is no such message or an id is missing.
pub(super) fn interactive(content: &Content, ids: &MetaIds) -> Option<Value> {
    Some(match content {
        Content::Buttons {
            header,
            text,
            footer,
            buttons,
        } => {
            let action = json!({ "buttons": answers("reply", buttons) });
            let all = with("button", text, footer, action);
            under(all, header, ids)?
        }
        Content::List {
            header,
            text,
            footer,
            button,
            sections,
        } => {
            let action = json!({ "button": button, "sections": options(sections) });
            let text_header = Header::Text {
                text: header.clone(),
            };
            under(with("list", text, footer, action), &text_header, ids)?
        }
        Content::Link {
            header,
            text,
            footer,
            label,
            address,
        } => {
            let all = with("cta_url", text, footer, opens(label, address));
            under(all, header, ids)?
        }
        Content::CallButton {
            text,
            label,
            minutes,
        } => {
            let mut calls = json!({ "display_text": label });
            if let Some(minutes) = minutes {
                calls["ttl_minutes"] = (*minutes).into();
            }
            let action = json!({ "name": "voice_call", "parameters": calls });
            with("voice_call", text, "", action)
        }
        Content::Cards { text, cards } => {
            let cards = cards.iter().enumerate();
            let cards = cards.map(|(place, one)| card(place, one, ids));
            let cards: Vec<Value> = cards.collect::<Option<_>>()?;
            with("carousel", text, "", json!({ "cards": cards }))
        }
        Content::AskFor { text, what } => match what {
            AskedFor::Location => {
                let action = json!({ "name": "send_location" });
                with("location_request_message", text, "", action)
            }
            AskedFor::Address => {
                let country = json!({ "country": ASKS_ADDRESS_IN });
                let action = json!({ "name": "address_message", "parameters": country });
                with("address_message", text, "", action)
            }
            AskedFor::PhoneNumber => {
                let action = json!({ "name": "request_contact_info" });
                with("request_contact_info", text, "", action)
            }
        },
        Content::Flow { text, label, .. } => {
            let opens = json!({
                "flow_message_version": FLOW_VERSION,
                "flow_id": ids.flow.as_ref()?,
                "flow_cta": label,
            });
            with(
                "flow",
                text,
                "",
                json!({ "name": "flow", "parameters": opens }),
            )
        }
        Content::CallPermission { text, .. } => {
            let action = json!({ "name": "call_permission_request" });
            with("call_permission_request", text, "", action)
        }
        _ => return None,
    })
}

/// A message of one type with its text and what can be tapped. What is empty is left out.
pub(super) fn with(kind: &str, text: &str, footer: &str, action: Value) -> Value {
    let mut all = json!({ "type": kind, "action": action });
    for (key, text) in [("body", text), ("footer", footer)] {
        if !text.trim().is_empty() {
            all[key] = json!({ "text": text });
        }
    }
    all
}

/// Puts something at the top of a message. Nothing when Meta doesn't have its file.
pub(super) fn under(mut all: Value, header: &Header, ids: &MetaIds) -> Option<Value> {
    let (kind, file) = match header {
        Header::None | Header::Location { .. } => return Some(all),
        Header::Text { text } if text.trim().is_empty() => return Some(all),
        Header::Text { text } => {
            all["header"] = json!({ "type": "text", "text": text });
            return Some(all);
        }
        Header::Image { file } => ("image", file.as_ref()?),
        Header::Video { file } | Header::Gif { file } => ("video", file.as_ref()?),
        Header::Document { file } => ("document", file.as_ref()?),
    };
    let mut given = ids.file(file)?;
    if kind == "document" {
        given["filename"] = file.name.clone().into();
    }
    all["header"] = json!({ "type": kind, kind: given });
    Some(all)
}

/// Answers to tap. Each goes by its place, and comes back with its words.
fn answers(kind: &str, answers: &[String]) -> Vec<Value> {
    let answers = answers.iter().enumerate();
    answers
        .map(|(place, title)| {
            let answer = json!({ "id": place.to_string(), "title": title });
            json!({ "type": kind, kind: answer })
        })
        .collect()
}

fn options(sections: &[ListSection]) -> Vec<Value> {
    let sections = sections.iter().enumerate();
    sections
        .map(|(at, section)| {
            let options = section.options.iter().enumerate();
            let rows = options.map(|(place, option)| {
                let mut row = json!({ "id": format!("{at}.{place}"), "title": option.name });
                if !option.note.trim().is_empty() {
                    row["description"] = option.note.as_str().into();
                }
                row
            });
            let mut all = json!({ "rows": rows.collect::<Vec<_>>() });
            if !section.title.trim().is_empty() {
                all["title"] = section.title.as_str().into();
            }
            all
        })
        .collect()
}

fn opens(label: &str, address: &str) -> Value {
    json!({ "name": "cta_url", "parameters": { "display_text": label, "url": address } })
}

/// A card with a picture or a video. Meta calls both kinds of card the same.
fn card(place: usize, card: &Card, ids: &MetaIds) -> Option<Value> {
    let file = card.file.as_ref()?;
    let kind = match file.mime.starts_with("video/") {
        true => "video",
        false => "image",
    };
    let action = match card.answers.is_empty() {
        true => opens(&card.label, &card.address),
        false => json!({ "buttons": answers("quick_reply", &card.answers) }),
    };
    let mut all = with("cta_url", &card.text, "", action);
    all["card_index"] = place.into();
    all["header"] = json!({ "type": kind, kind: ids.file(file)? });
    Some(all)
}
