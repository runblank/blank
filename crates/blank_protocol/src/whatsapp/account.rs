//! How the account at Meta stands, which all numbers share.

use blank_whatsapp::Money;
use serde::{Deserialize, Serialize};

use super::{Number, Quality};

/// How the account at Meta stands.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The name of the business at Meta.
    pub business: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<i64>,
    /// How many people can be written to first in a day. Missing when there is no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people_a_day: Option<u32>,
    /// How many were written to today, across all numbers.
    pub people_today: u32,
    pub paying: Paying,
    pub numbers: Vec<AccountNumber>,
}

/// How Meta gets its money.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "with", rename_all = "snake_case")]
pub enum Paying {
    /// Nothing is set up, or Meta doesn't tell.
    Unknown,
    /// An invoice every month to a card, with its last four digits.
    Card { ends_in: Option<String> },
    /// Money added before it is used.
    Added { left: Money },
}

/// One number as Meta sees it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountNumber {
    pub number: Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    /// The name customers see. Missing while Meta is still checking it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_name: Option<String>,
}
