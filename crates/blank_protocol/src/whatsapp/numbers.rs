//! What is set for one number.

use blank_whatsapp::FileRef;
use serde::{Deserialize, Serialize};

use super::{ListOf, Number};

/// One number with everything that is set for it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberFound {
    pub number: Number,
    pub profile: Profile,
    pub calls: CallSettings,
    pub new_chat: NewChat,
    /// Messages wait when somebody's security code changes, until a person has looked.
    pub hold_on_new_code: bool,
    /// How many people are blocked.
    pub blocked: u64,
    pub blue_tick: BlueTick,
    pub username: Usernames,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_set_at: Option<i64>,
    /// Where Meta keeps its messages.
    pub kept_in: KeptIn,
}

/// What customers see when they open the business in WhatsApp.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// A new name that Meta is still checking.
    pub name_in_review: Option<String>,
    /// The kind of business, as Meta names it.
    pub category: String,
    pub photo: Option<FileRef>,
    pub about: String,
    pub description: String,
    pub address: String,
    pub email: String,
    pub websites: Vec<String>,
}

/// How a number takes calls.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallSettings {
    pub on: bool,
    /// The hours of the seven days, Monday first. Missing when people can call at any time.
    pub hours: Option<Vec<Hours>>,
    /// Days that differ from it, the nearest first.
    pub special_days: Vec<SpecialDay>,
    pub button_for: ButtonFor,
    /// What a caller hears when nobody answers. Missing when nothing happens.
    pub voicemail: Option<Voicemail>,
    pub offer_call_back: bool,
    pub record: Option<Recording>,
    pub phone_system: Option<PhoneSystem>,
    /// Since when Meta has voicemail on by itself, because too many calls went unanswered.
    pub voicemail_forced_at: Option<i64>,
}

/// The times people can call on one day, as `HH:MM` from and to. None means closed.
pub type Hours = Vec<(String, String)>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecialDay {
    /// As `YYYY-MM-DD`.
    pub day: String,
    pub hours: Hours,
}

/// Who sees the button to call.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonFor {
    #[default]
    Everyone,
    Nobody,
    /// People of these countries, as ISO codes of two letters.
    Countries(Vec<String>),
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voicemail {
    pub greeting: Greeting,
    /// How long it rings first.
    pub after_seconds: u32,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "says", rename_all = "snake_case")]
pub enum Greeting {
    /// One of Meta's own sentences, by its first words, in one language.
    Meta {
        text: String,
        language: String,
    },
    Recording {
        file: FileRef,
        seconds: u32,
    },
}

/// Calls are recorded, and both people hear that first.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recording {
    pub sound: bool,
    pub text: bool,
    pub reason: String,
    pub language: String,
}

/// The company's own phone system that takes the calls. Its password is never told here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneSystem {
    pub server: String,
    pub port: u16,
}

/// What somebody sees when they open a new chat.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NewChat {
    /// Questions to tap.
    pub questions: Vec<String>,
    pub commands: Vec<Command>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    pub does: String,
}

/// How a number stands with the blue tick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueTick {
    /// Since when the number is on WhatsApp's platform for businesses.
    pub since: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<i64>,
    pub name_approved: bool,
    pub answer: BlueTickAnswer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum BlueTickAnswer {
    NotAsked,
    Waiting {
        asked_at: i64,
    },
    Yes {
        at: i64,
    },
    /// Meta said no, and from when it can be asked again.
    No {
        at: i64,
        again_at: i64,
    },
}

/// The username of a number and what Meta lets it do with it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usernames {
    pub now: Option<String>,
    /// Names Meta keeps free for the business.
    pub reserved: Vec<String>,
    /// All changes of 14 days are used up until then.
    pub locked_until: Option<i64>,
    /// Meta gives this number one.
    pub allowed: bool,
}

/// Where Meta keeps the messages of a number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptIn {
    #[default]
    MetaDecides,
    /// A country, as an ISO code of two letters.
    Country(String),
    /// Meta deletes every message after an hour.
    OneHour,
}

/// Gives a number another PIN. It has no `Debug`, so that the PIN is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPin {
    /// The number's name.
    pub number: String,
    /// Six digits.
    pub pin: String,
}

/// Asks for a part of the people one number has blocked.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedOf {
    /// The number's name.
    pub number: String,
    pub list: ListOf,
}

/// Somebody a number has blocked.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedPerson {
    pub chat: String,
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub at: i64,
}
