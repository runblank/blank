//! Lines in a chat that nobody wrote: what happened to the chat or to the group.

use serde::{Deserialize, Serialize};

/// What happened to a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum SystemNews {
    Blocked,
    Unblocked,
    /// The customer's security code changed.
    CodeChanged,
    /// Somebody here said that it is still the same person.
    SamePerson,
    /// The customer stopped offers in WhatsApp.
    OffersStopped,
    /// The customer takes offers again.
    OffersResumed,
    /// The customer changed their number.
    NumberChanged {
        phone: String,
    },
    /// Messages to them are free until this moment, in seconds since 1970 (UTC).
    FreeUntil {
        at: i64,
    },
    /// They missed so many calls in a row that the business has to ask again.
    CallsMissed {
        calls: u32,
    },
}

/// What happened to a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum GroupNews {
    /// Somebody here made it.
    Made,
    /// Somebody here deleted it.
    Deleted,
    /// WhatsApp closed it.
    Closed,
    Joined {
        person: String,
    },
    Left {
        person: String,
    },
    Removed {
        person: String,
    },
    /// The link went to this many people.
    LinkSent {
        people: u32,
    },
}
