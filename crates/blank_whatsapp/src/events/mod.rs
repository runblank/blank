//! What Meta tells the machine of a business, from its events into plain data. What is done
//! with it is not decided here. None of these has a `Debug`, so that a phone number or the
//! words of a message are never printed by accident.

mod before;
mod calls;
mod content;
mod form;
mod groups;
mod groups_at_meta;
mod messages;
mod people;
mod statuses;
#[cfg(test)]
mod tests;
mod who;

use serde_json::Value;

pub use before::{Before, OldChats, OldMessage};
pub use calls::{CallCame, CallSaid, Spoken, spoken};
pub use groups::{GROUP_FIELDS, GroupCame, GroupSaid};
pub use groups_at_meta::{GroupAtMeta, wish_at_meta};
pub use messages::{Ad, MessageCame, Said};
pub use people::{ContactCame, OffersSaid};
pub use statuses::{Price, Status, Trouble};
pub use who::Who;

/// One change out of an event. Meta puts several into one when much happens at once.
#[derive(Clone, Copy)]
pub struct Change<'a> {
    /// What it is about, such as `messages`.
    pub field: &'a str,
    /// What it stands in: one account of the business.
    pub entry: &'a Value,
    /// The change as it came, with its field and its value.
    pub whole: &'a Value,
}

impl<'a> Change<'a> {
    /// The changes of an event in their order. One that doesn't say what it is about has an
    /// empty field. Gives nothing when it is no event of Meta's.
    pub fn all(event: &'a Value) -> Option<Vec<Change<'a>>> {
        let mut all = Vec::new();
        for entry in event["entry"].as_array()? {
            for whole in entry["changes"].as_array()? {
                let field = whole["field"].as_str().unwrap_or_default();
                all.push(Change {
                    field,
                    entry,
                    whole,
                });
            }
        }
        Some(all)
    }

    pub fn value(&self) -> &'a Value {
        &self.whole["value"]
    }

    /// Meta's id of the number it is about, when it names one.
    pub fn number(&self) -> Option<&'a str> {
        text(&self.value()["metadata"]["phone_number_id"])
    }
}

/// A text that is there and not empty.
fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}

/// The same as a text of its own, and empty when there is none.
fn written(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}
