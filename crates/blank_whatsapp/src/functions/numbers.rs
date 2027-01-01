//! What can be set for a number, and what only a person can do.

use serde::{Deserialize, Serialize};

use super::{Stands, library};

/// Changes a number's name, its profile, or what happens when a security code changes.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SaveNumber {
    /// Its name now.
    pub number: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<SetProfile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_on_new_code: Option<bool>,
}

/// What customers see. What is missing stays as it is, and an empty text takes it away.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetProfile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The path of a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub websites: Option<Vec<String>>,
}

library!(SaveNumber, "save_number", Inside, Change "numbers", SaveNumber);

/// Gives a number a username, or takes it away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetUsername {
    pub number: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Take the name from the number of the business that has it now.
    #[serde(default)]
    pub move_here: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsernameStands {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Names that are free for it, while it has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free: Vec<String>,
}

library!(SetUsername, "set_username", Inside, Change "numbers", UsernameStands);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskBlueTick {
    pub number: String,
}

library!(AskBlueTick, "ask_blue_tick", Inside, Change "numbers", Stands);

/// Says where Meta keeps a number's messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetStorage {
    pub number: String,
    /// `Where Meta decides`, `Delete after 1 hour`, or a country by name.
    pub keep_in: String,
}

library!(SetStorage, "set_storage", Inside, Change "numbers", SetStorage);

/// Puts a row on Today for something only a person can do.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskPerson {
    pub step: PersonStep,
    /// The number, the payment account or the person it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// One sentence for the person.
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonStep {
    #[serde(rename = "connect number")]
    ConnectNumber,
    #[serde(rename = "name number")]
    NameNumber,
    #[serde(rename = "move number")]
    MoveNumber,
    #[serde(rename = "connect again")]
    ConnectAgain,
    #[serde(rename = "disconnect number")]
    DisconnectNumber,
    #[serde(rename = "verify business")]
    VerifyBusiness,
    #[serde(rename = "add card")]
    AddCard,
    #[serde(rename = "add money")]
    AddMoney,
    #[serde(rename = "accept offer terms")]
    AcceptOfferTerms,
    #[serde(rename = "sign price agreement")]
    SignPriceAgreement,
    #[serde(rename = "connect payments")]
    ConnectPayments,
    #[serde(rename = "ask Meta for a review")]
    AskForReview,
    #[serde(rename = "change PIN")]
    ChangePin,
    #[serde(rename = "call somebody")]
    CallSomebody,
    #[serde(rename = "answer a customer")]
    AnswerCustomer,
}

impl PersonStep {
    /// The step with this name, such as `add money`.
    pub fn named(name: &str) -> Option<Self> {
        serde_json::from_value(name.into()).ok()
    }
}

/// The row on Today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedPerson {
    pub row: i64,
}

library!(AskPerson, "ask_person", Inside, See "numbers", AskedPerson);
