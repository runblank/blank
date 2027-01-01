//! What a customer filled in: an address, a flow, or the question whether they may be called.

use serde_json::Value;

use super::{Said, text};
use crate::account::moment;
use crate::{Answered, CallAnswer, Content, FileRef, FlowAnswer, FlowAnswers};

/// The lines of an address in the order WhatsApp asks for them: Meta's name of each and how
/// WhatsApp writes it.
const ADDRESS: [(&str, &str); 11] = [
    ("name", "Name"),
    ("phone_number", "Phone number"),
    ("house_number", "Flat or house number"),
    ("floor_number", "Floor number"),
    ("tower_number", "Tower number"),
    ("building_name", "Building or apartment name"),
    ("address", "Address"),
    ("landmark_area", "Landmark or area"),
    ("city", "City"),
    ("state", "State"),
    ("in_pin_code", "Pin code"),
];

/// An address or the answers of a flow. Meta gives both as JSON inside a text.
pub(super) fn filled_in(answer: &Value) -> Option<Content> {
    let given: Value = serde_json::from_str(answer["response_json"].as_str()?).ok()?;
    if answer["name"] == "address_message" {
        let lines = ADDRESS.iter().filter_map(|(key, name)| {
            let line = text(&given["values"][*key])?;
            Some((name.to_string(), line.to_string()))
        });
        let lines: Vec<(String, String)> = lines.collect();
        return (!lines.is_empty()).then_some(Content::Address { lines });
    }
    let answers = given.as_object()?.iter().filter_map(|(ask, answer)| {
        Some(FlowAnswer {
            ask: ask.clone(),
            column: None,
            answer: match answer {
                _ if ask == "flow_token" => return None,
                Value::String(text) => Answered::Text(text.clone()),
                Value::Number(number) => Answered::Text(number.to_string()),
                Value::Bool(yes) => Answered::Yes(*yes),
                Value::Array(given) if given.iter().any(Value::is_object) => {
                    Answered::Files(given.iter().filter_map(added).collect())
                }
                Value::Array(chosen) => {
                    let chosen = chosen.iter().map(|one| Some(one.as_str()?.to_string()));
                    Answered::Choices(chosen.collect::<Option<_>>()?)
                }
                _ => return None,
            },
        })
    });
    // Which flow it was, only the message with its button knows.
    Some(Content::FlowAnswer(FlowAnswers {
        flow: String::new(),
        answers: answers.collect(),
        saved_in: None,
    }))
}

/// A photo or document that somebody added in a flow.
fn added(file: &Value) -> Option<FileRef> {
    let about = |key: &str| file[key].as_str().unwrap_or_default().to_string();
    let id = match &file["id"] {
        Value::Number(id) => id.to_string(),
        id => text(id)?.to_string(),
    };
    Some(FileRef {
        at_meta: Some(id),
        name: about("file_name"),
        mime: about("mime_type"),
        ..FileRef::default()
    })
}

/// Whether the business may call them.
pub(super) fn may_call(answer: &Value) -> Option<Said> {
    Some(Said::MayCall {
        answer: match answer["response"].as_str()? {
            "accept" if answer["is_permanent"] == true => CallAnswer::Always,
            "accept" => CallAnswer::Until {
                at: moment(&answer["expiration_timestamp"])?,
            },
            _ => CallAnswer::No,
        },
        by_itself: answer["response_source"] == "automatic",
    })
}
