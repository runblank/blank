//! Calls, in their list and in a chat, and the one that goes on.
//!
//! The voices of a call never come through the server. They go between the computer of whoever
//! is on the call and Meta. For that the two tell each other once how they can be reached and
//! which sound they understand, in the words of WebRTC (SDP). Those words, called the sound
//! here, are all that is passed on.

use blank_whatsapp::{FileRef, Refusal};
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

/// Does one thing with a call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum CallStep {
    /// Takes a call that rings. Only the first one to do it gets it, and the answer holds
    /// Meta's offer.
    Take { call: String },
    /// Gives the answer of this computer to Meta's offer, after taking a call.
    Answer { call: String, sound: String },
    /// This computer is connected with Meta, so the customer stops hearing it ring. Nobody is
    /// heard before this is answered.
    Connected { call: String },
    /// Calls the person of a chat, with the offer of this computer. Meta's answer to it comes
    /// a little later and stands in [`CallNow`].
    Make { chat: String, sound: String },
    /// Ends a call, or declines one that rings.
    End { call: String },
}

/// What came of a step.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallStepped {
    /// How the call stands now. Missing when there is no such call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallNow>,
    /// Why the step was not done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refusal>,
}

/// Names one call.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallOf {
    pub call: String,
}

/// How one call stands for the person who asks.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallNow {
    pub call: String,
    pub chat: String,
    /// The other person's name. Empty when only their phone number is known.
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// The number of the business.
    pub number: String,
    pub from_customer: bool,
    pub state: CallState,
    /// What Meta said of its sound: its offer once a call is taken, or its answer once it has
    /// one to a call that was made. Only whoever is on the call gets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
}

/// How far a call is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CallState {
    /// It rings, here or at the customer.
    Ringing,
    /// The person who asks has taken it, and its sound isn't connected yet.
    Taken,
    /// Somebody else of the team has it.
    Elsewhere,
    Talking {
        since: i64,
    },
    Ended,
}
