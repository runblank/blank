//! A customer as Meta names them.

use serde_json::Value;

use super::text;
use crate::digits;

/// A customer as Meta names them. Somebody with a username can hide their phone number, and
/// before Meta gave people ids there was nothing but the number.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Who {
    /// Meta's id of them, which is another one for every business.
    pub id: Option<String>,
    /// With the plus in front.
    pub phone: Option<String>,
    /// The name they gave themselves.
    pub name: Option<String>,
    pub username: Option<String>,
    /// Stands for their security code. It is another one once the code changes.
    pub code: Option<String>,
}

impl Who {
    /// Somebody by their phone number, by Meta's id, or by both.
    pub(super) fn named(phone: &Value, id: &Value) -> Option<Who> {
        let phone = text(phone).map(digits).filter(|digits| !digits.is_empty());
        let who = Who {
            id: text(id).map(str::to_string),
            phone: phone.map(|digits| format!("+{digits}")),
            ..Who::default()
        };
        who.is_known().then_some(who)
    }

    fn is_known(&self) -> bool {
        self.id.is_some() || self.phone.is_some()
    }

    fn is(&self, other: &Who) -> bool {
        self.id.is_some() && self.id == other.id
            || self.phone.is_some() && self.phone == other.phone
    }

    /// Adds what the event's list of contacts says about them. `alone` means that the event is
    /// about one person, whose number there can be written another way.
    pub(super) fn with_contact(mut self, value: &Value, alone: bool) -> Who {
        let contacts = value["contacts"].as_array();
        let contacts = contacts.map(Vec::as_slice).unwrap_or_default();
        let found = contacts.iter().find(|contact| {
            Who::named(&contact["wa_id"], &contact["user_id"]).is_some_and(|who| who.is(&self))
        });
        let only = contacts.first().filter(|_| alone && contacts.len() == 1);
        if let Some(contact) = found.or(only) {
            let own = |value: &Value| text(value).map(str::to_string);
            self.id = self.id.or(own(&contact["user_id"]));
            self.name = own(&contact["profile"]["name"]);
            self.username = own(&contact["profile"]["username"]);
            self.code = own(&contact["identity_key_hash"]);
        }
        self
    }
}
