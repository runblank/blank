//! What Meta is asked with to send a message: the JSON of every kind. To whom it goes is added
//! by whoever sends it.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::{Contact, Content, FileRef, Location};

mod interactive;
mod selling;
mod template;

/// What Meta knows by ids of its own. Whoever sends a message looks up those it needs.
#[derive(Clone, Default)]
pub struct MetaIds {
    /// The files that Meta has, by where each lies in the files folder.
    pub files: BTreeMap<String, String>,
    /// The flow that a button opens.
    pub flow: Option<String>,
    /// The catalog that the products are in.
    pub catalog: Option<String>,
    /// The company behind a payment account, as Meta calls it. Missing for a UPI ID.
    pub paid_through: Option<String>,
    /// What Meta knows an order by, when that isn't the order's own number.
    pub order: Option<String>,
}

impl MetaIds {
    fn file(&self, file: &FileRef) -> Option<Value> {
        let id = self.files.get(file.path.as_ref()?)?;
        Some(json!({ "id": id }))
    }
}

impl Content {
    /// The type Meta has for this message, and what goes under that name. Nothing when a
    /// business can't send such a message, or when an id is missing.
    pub fn for_meta(&self, ids: &MetaIds) -> Option<(&'static str, Value)> {
        Some(match self {
            Content::Text { text } | Content::GroupLink { text, .. } => {
                ("text", json!({ "body": text, "preview_url": true }))
            }
            Content::Photo { file, text } => ("image", captioned(ids.file(file)?, text)),
            Content::Video { file, text } => ("video", captioned(ids.file(file)?, text)),
            Content::Document { file, text } => {
                let mut document = captioned(ids.file(file)?, text);
                document["filename"] = file.name.clone().into();
                ("document", document)
            }
            Content::Sticker { file } => ("sticker", ids.file(file)?),
            Content::Voice { file, .. } => {
                let mut sound = ids.file(file)?;
                // Meta takes no other kind of sound as a voice message.
                if file.mime.starts_with("audio/ogg") {
                    sound["voice"] = true.into();
                }
                ("audio", sound)
            }
            Content::Location(place) => ("location", location(place)),
            Content::Contact(person) => ("contacts", json!([contact(person)])),
            _ => {
                let tapped = interactive::interactive(self, ids);
                let all = tapped.or_else(|| selling::selling(self, ids))?;
                ("interactive", all)
            }
        })
    }
}

fn captioned(mut file: Value, text: &str) -> Value {
    if !text.trim().is_empty() {
        file["caption"] = text.into();
    }
    file
}

/// A place. Meta wants no empty name and no empty address.
fn location(place: &Location) -> Value {
    let mut all = Map::new();
    all.insert("latitude".into(), place.latitude.into());
    all.insert("longitude".into(), place.longitude.into());
    for (key, text) in [("name", &place.name), ("address", &place.address)] {
        if !text.trim().is_empty() {
            all.insert(key.into(), text.as_str().into());
        }
    }
    all.into()
}

/// Somebody's contact. With the number as WhatsApp's own id the phone offers to write to them.
fn contact(person: &Contact) -> Value {
    let name = person.name.trim();
    // Meta wants a part of the name beside the whole of it.
    let (first, last) = name.split_once(' ').unwrap_or((name, ""));
    let mut all = json!({
        "name": { "formatted_name": name, "first_name": first },
        "phones": [{ "phone": person.phone, "wa_id": digits(&person.phone) }],
    });
    if !last.trim().is_empty() {
        all["name"]["last_name"] = last.trim().into();
    }
    if !person.email.is_empty() {
        all["emails"] = json!([{ "email": person.email }]);
    }
    if !person.company.is_empty() {
        all["org"] = json!({ "company": person.company });
    }
    all
}

fn digits(phone: &str) -> String {
    phone.chars().filter(char::is_ascii_digit).collect()
}

#[cfg(test)]
mod tests;
