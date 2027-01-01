//! Who would get a campaign: people of the owner's own lists.

use std::collections::BTreeMap;

use blank_core::{Filter, Json};
use blank_whatsapp::{Money, ValueFrom};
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
    /// An earlier campaign. Whoever got that one doesn't get this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave_out_campaign: Option<String>,
    /// The number it goes out from, for how many people it can write to in a day.
    pub number: String,
    /// The template, which decides who is left out and what it costs.
    #[serde(default)]
    pub template: Option<TemplateOf>,
    /// Where the value of each variable comes from. Whoever has none is left out.
    #[serde(default)]
    pub values: BTreeMap<String, ValueFrom>,
    /// The most one delivery may cost in this campaign.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest_price: Option<f64>,
    /// Words that the rows to read have to hold. They change nothing about who gets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// Also reads the rows of the ones who don't get it, for ticking people by hand.
    #[serde(default)]
    pub everybody: bool,
    /// Also gives the keys of all rows that are found, for ticking all of them at once.
    #[serde(default)]
    pub all_keys: bool,
    /// Which people to read with their values.
    #[serde(default)]
    pub from: u64,
    #[serde(default)]
    pub count: u64,
}

/// Who would get a campaign.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Audience {
    /// How many people get it.
    pub gets_it: u64,
    /// The rows that were asked for, how many the search leaves, and how many the list has.
    pub people: Listed<AudiencePerson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all_keys: Vec<Json>,
    pub left_out: Vec<LeftOut>,
    /// How many get it on each day, today first, when they are more than can be written to now.
    pub days: Vec<u64>,
    /// What it costs about, or at most when there is a highest price. Missing when Blank doesn't
    /// know the prices where some of them live.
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
    /// Why they don't get it. Somebody unticked by hand has no reason of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOutWhy>,
    /// Somebody unticked them, or ticked only others.
    #[serde(default)]
    pub unticked: bool,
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
