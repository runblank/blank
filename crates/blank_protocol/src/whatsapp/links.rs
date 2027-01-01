//! Links that open a chat or a call, greetings for ads, and links to sign up for offers.

use serde::{Deserialize, Serialize};

/// A short link with its QR code.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkLine {
    pub id: String,
    /// Where it stands, as the team calls it.
    pub name: String,
    pub number: String,
    pub opens: Opens,
    /// The message that is filled in for them.
    pub text: String,
    pub address: String,
    pub edited_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opens {
    Chat,
    Call,
}

/// What people see first when they come from an ad.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdGreeting {
    pub id: String,
    pub name: String,
    /// Missing when it is for every number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    pub text: String,
    /// Questions to tap.
    pub questions: Vec<String>,
    /// Or one message that is filled in for them.
    pub first_message: String,
    pub edited_at: i64,
    /// An ad that uses it is running, so Meta doesn't let it be changed.
    pub ad_running: bool,
}

/// A link where people sign up for offers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignupLink {
    pub id: String,
    pub name: String,
    pub number: String,
    /// What they sign up for.
    pub sign_up_for: String,
    /// What they get afterwards.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The list each of them is saved in.
    pub save_in: String,
    pub privacy_policy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    pub on: bool,
    pub address: String,
    pub signed_up: u64,
    pub edited_at: i64,
}
