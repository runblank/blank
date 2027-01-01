//! Connecting a number in the browser, and what a window tells while a chat is open.

use serde::{Deserialize, Serialize};

/// Asks to begin connecting a number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectBegin {
    /// It stays on the phone too, and isn't used only in Blank.
    pub on_phone: bool,
    /// The name of the number that connects again, or moves into Blank only.
    #[serde(default)]
    pub number: Option<String>,
}

/// Where the browser should go. It has no `Debug`, because the address holds the secret of
/// this one try.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectUrl {
    /// Names the try for asking how it stands.
    pub attempt: String,
    pub url: String,
}

/// Names one try to connect a number.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptOf {
    pub attempt: String,
}

/// How a try to connect a number stands.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConnectState {
    /// Nobody has finished in the browser yet.
    Waiting,
    /// It is connected under this name, and the team can give it another.
    Connected { number: String, phone: String },
    /// Somebody closed the page or said no.
    Canceled,
    /// It didn't work, for a reason in words.
    Failed { why: String },
}

/// Somebody looks at a chat, or types in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InChat {
    pub chat: String,
}

/// Somebody goes to Meta to ask for a review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewAsked {
    /// The chat with the message that Meta read as an offer. Missing: what Meta holds back
    /// from the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
}
