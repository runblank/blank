//! How far a message got, as Meta tells it.

use serde_json::Value;

use super::{Who, text, written};
use crate::account::moment;

/// How far one message got.
#[derive(Clone, PartialEq, Eq)]
pub struct Status {
    /// Meta's id of the message.
    pub message: String,
    /// `accepted`, `delivered`, `read`, `played` or `failed`.
    pub state: &'static str,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    /// Who it went to. In a group, the one member this is about.
    pub who: Option<Who>,
    /// Meta's id of the group it went to.
    pub group: Option<String>,
    /// What Blank wrote on the message when it sent it: its own id of it.
    pub ours: Option<String>,
    /// Meta's id of the template of a campaign where Meta chooses, which sent it by itself.
    pub chosen_by: Option<String>,
    /// Meta's id of the template it made of a message that was written without one.
    pub made_template: Option<String>,
    pub price: Option<Price>,
    /// Until when everything to them is free, after they came from an ad.
    pub free_until: Option<i64>,
    pub trouble: Option<Trouble>,
}

/// What Meta charges for a message. It doesn't say how much money that is.
#[derive(Clone, PartialEq, Eq)]
pub struct Price {
    pub costs: bool,
    /// Such as `marketing` or `service`.
    pub category: String,
}

/// Why Meta didn't deliver something.
#[derive(Clone, PartialEq, Eq)]
pub struct Trouble {
    pub number: i64,
    /// Meta's own words.
    pub words: String,
}

impl Status {
    /// Reads one status out of a change. Gives nothing when it can't be read.
    pub fn read(value: &Value, status: &Value) -> Option<Status> {
        let in_group = status["recipient_type"] == "group";
        let who = match in_group {
            true => Who::named(
                &status["recipient_participant_id"],
                &status["recipient_participant_user_id"],
            ),
            false => Who::named(&status["recipient_id"], &status["recipient_user_id"]),
        };
        let pricing = &status["pricing"];
        let price = pricing["billable"].as_bool().map(|costs| Price {
            costs,
            category: written(&pricing["category"]),
        });
        let id = |id: &Value| match id {
            Value::Number(id) => Some(id.to_string()),
            id => text(id).map(str::to_string),
        };
        let chosen_by = id(&status["context"]["message_template_id"]);
        let conversation = &status["conversation"];
        let from_ad = pricing["type"] == "free_entry_point"
            || conversation["origin"]["type"] == "referral_conversion";
        Some(Status {
            message: text(&status["id"])?.to_string(),
            state: match status["status"].as_str()? {
                "sent" => "accepted",
                "delivered" => "delivered",
                "read" => "read",
                "played" => "played",
                "failed" => "failed",
                _ => return None,
            },
            at: moment(&status["timestamp"])?,
            who: who.map(|who| who.with_contact(value, false)),
            group: text(&status["recipient_id"])
                .filter(|_| in_group)
                .map(str::to_string),
            // Meta writes something of its own there when it sends by itself.
            ours: text(&status["biz_opaque_callback_data"])
                .filter(|_| chosen_by.is_none())
                .map(str::to_string),
            chosen_by,
            made_template: id(&status["template_id"]),
            price,
            free_until: moment(&conversation["expiration_timestamp"]).filter(|_| from_ad),
            trouble: Trouble::read(&status["errors"]),
        })
    }
}

impl Trouble {
    /// The first of Meta's errors.
    pub fn read(errors: &Value) -> Option<Trouble> {
        let error = &errors[0];
        let words = [&error["error_data"]["details"], &error["message"]];
        let words = words.into_iter().chain([&error["title"]]).find_map(text);
        Some(Trouble {
            number: error["code"].as_i64()?,
            words: words.unwrap_or_default().to_string(),
        })
    }
}
