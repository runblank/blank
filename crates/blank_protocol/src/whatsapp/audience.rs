//! Who would get a campaign: people of the owner's own lists.

use blank_core::{Filter, Json};
use blank_whatsapp::Money;
use serde::{Deserialize, Serialize};

use super::{Listed, TemplateOf};

/// Asks who would get a campaign: one of the owner's lists, narrowed by filters, and people
/// ticked or unticked by hand.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AudienceOf {
    /// The list's id.
    pub list: String,
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// The keys of the only rows to take. Empty takes every row.
    #[serde(default)]
    pub only: Vec<Json>,
    /// The keys of rows to leave out.
    #[serde(default)]
    pub leave_out: Vec<Json>,
    /// The number it goes out from, for how many people it can write to in a day.
    pub number: String,
    /// The template, which decides who is left out and what it costs.
    #[serde(default)]
    pub template: Option<TemplateOf>,
    /// Which people to read with their values.
    #[serde(default)]
    pub from: u64,
    #[serde(default)]
    pub count: u64,
}

/// Who would get a campaign.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Audience {
    /// The people who get it, as far as they were asked for, and how many there are.
    pub people: Listed<AudiencePerson>,
    pub left_out: Vec<LeftOut>,
    /// How many get it on each day, when they are more than the number can write to in one.
    pub days: Vec<u64>,
    /// What it costs about, or at most when the template has a highest price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<Money>,
    pub at_most: bool,
}

/// One person of an audience with the values of their row.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AudiencePerson {
    pub key: Json,
    pub person: String,
    pub phone: String,
    /// What each column holds, written as it is sent.
    pub values: Vec<(String, String)>,
}

/// Why people of the list don't get the campaign, and how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub why: LeftOutWhy,
    pub count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOutWhy {
    /// They asked not to get offers.
    AskedToStop,
    /// Meta delivers no offers to numbers in the United States.
    UnitedStates,
    NoPhone,
    /// The same number stands in another row.
    Twice,
    Blocked,
    /// A variable has no value for them.
    NoValue,
}

/// One of the owner's lists that has a column with phone numbers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudienceList {
    /// The list's id.
    pub list: String,
    pub name: String,
    /// The column with the phone numbers.
    pub phone: String,
    /// How many different people it holds.
    pub people: u64,
}
