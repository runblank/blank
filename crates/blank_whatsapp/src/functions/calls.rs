//! What can be done about calls.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Sent, library};

/// Asks somebody whether the business may call them.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskToCall {
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// After 24 hours: a template that carries the question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

library!(AskToCall, "ask_to_call", Person, Add "messages", Sent);

/// Sets how a number takes calls. What is missing stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetCalls {
    pub number: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The times of each day, by its name. A day without times is closed; no day at all means
    /// any time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<BTreeMap<String, Vec<Times>>>,
    /// Days that differ. They are added to the ones that are there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_days: Option<Vec<SpecialDay>>,
    /// `everyone`, `nobody`, or countries by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button_for: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voicemail: Option<SetVoicemail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer_call_back: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<SetRecording>,
    /// From a form: the special days replace the ones that are there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub only_these_days: bool,
}

/// From and to, as `HH:MM`.
pub type Times = (String, String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Weekday::Monday => "Monday",
            Weekday::Tuesday => "Tuesday",
            Weekday::Wednesday => "Wednesday",
            Weekday::Thursday => "Thursday",
            Weekday::Friday => "Friday",
            Weekday::Saturday => "Saturday",
            Weekday::Sunday => "Sunday",
        }
    }

    /// How a function names it.
    pub fn key(self) -> String {
        self.name().to_lowercase()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecialDay {
    /// Like 2027-01-14.
    pub day: String,
    pub hours: Vec<Times>,
}

/// What a caller hears when nobody answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetVoicemail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The first words of one of Meta's greetings, or the path of a recording.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub greeting: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// 5, 10, 15, 20, 25 or 30.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_seconds: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetRecording {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Callers hear it before the recording starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// From a form: what is kept of a call. Missing: the sound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<RecordedAs>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordedAs {
    #[default]
    Sound,
    Text,
    #[serde(rename = "sound and text")]
    SoundAndText,
}

library!(SetCalls, "set_calls", Inside, Change "numbers", SetCalls);

/// Hands the calls of a number to the company's own phone system, or takes them back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetPhoneSystem {
    pub number: String,
    /// Missing brings the calls back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u32>,
}

/// What somebody has to enter in the phone system. It has no `Debug`, because of the password.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneSystemStands {
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

library!(SetPhoneSystem, "set_phone_system", Inside, Change "numbers", PhoneSystemStands);
