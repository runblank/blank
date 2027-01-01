//! People in the phone book of the business's phone, and who wants offers.

use serde_json::Value;

use super::{Who, text};
use crate::account::moment;

/// Somebody in the phone book of the business's phone.
#[derive(Clone, PartialEq, Eq)]
pub struct ContactCame {
    /// Their name is the one in the phone book, and missing once they were taken out of it.
    pub who: Who,
    /// When it was changed, in seconds since 1970 (UTC).
    pub at: i64,
}

/// A customer stopped offers in WhatsApp, or takes them again.
#[derive(Clone, PartialEq, Eq)]
pub struct OffersSaid {
    pub who: Who,
    pub stopped: bool,
    /// In seconds since 1970 (UTC).
    pub at: i64,
}

impl ContactCame {
    pub fn read(entry: &Value) -> Option<ContactCame> {
        let contact = &entry["contact"];
        let mut who = Who::named(&contact["phone_number"], &contact["user_id"])?;
        let name = text(&contact["full_name"]).or_else(|| text(&contact["first_name"]));
        who.name = match entry["action"].as_str()? {
            "remove" => None,
            _ => name.map(str::to_string),
        };
        who.username = text(&contact["username"]).map(str::to_string);
        let at = moment(&entry["metadata"]["timestamp"])?;
        Some(ContactCame { who, at })
    }
}

impl OffersSaid {
    /// Reads one out of a change. Gives nothing when it is about something else than offers.
    pub fn read(value: &Value, said: &Value) -> Option<OffersSaid> {
        let who = Who::named(&said["wa_id"], &said["user_id"])?;
        Some(OffersSaid {
            who: who.with_contact(value, false),
            stopped: match said["value"].as_str()? {
                "stop" => true,
                "resume" => false,
                _ => return None,
            },
            at: moment(&said["timestamp"])?,
        })
    }
}
