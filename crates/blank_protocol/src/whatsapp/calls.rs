//! Calls, in their list and in a chat.

use blank_whatsapp::FileRef;
use serde::{Deserialize, Serialize};

use super::ListOf;

/// Asks for a part of the list of calls.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallsOf {
    /// Only calls that nobody took, with or without a voicemail.
    #[serde(default)]
    pub missed: bool,
    pub list: ListOf,
}

/// One call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub chat: String,
    /// The other person's name. Empty when only their phone number is known.
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// The number of the business.
    pub number: String,
    pub kind: CallKind,
    /// It is still going on.
    #[serde(default)]
    pub live: bool,
    /// Who of the team took or made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_by: Option<String>,
    pub at: i64,
    /// How long it lasted, or how long the voicemail is.
    pub seconds: u32,
    /// Nobody has called back yet.
    pub call_back: bool,
    /// The recording of the call, or the voicemail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<FileRef>,
    /// What was said, line by line.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<Said>,
}

/// What a call was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallKind {
    Incoming,
    Outgoing,
    /// They called and nobody took it.
    Missed,
    /// They called, nobody took it and they left a voicemail.
    Voicemail,
    /// The team called and they didn't answer.
    NoAnswer,
}

/// What one person said in a call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    /// Who said it. Empty when that isn't known, as in a voicemail.
    pub by: String,
    pub text: String,
}
