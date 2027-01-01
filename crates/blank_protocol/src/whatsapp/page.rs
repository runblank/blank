//! What every list of WhatsApp has in common: it is read in parts.

use blank_core::ListQuery;
use serde::{Deserialize, Serialize};

/// Asks for a part of a list: what to search, filter and sort by, and which rows. A column
/// is named as in its table. It has no `Debug`, because of the words that are searched.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListOf {
    #[serde(default)]
    pub find: ListQuery,
    /// How many rows to leave out before the first one.
    #[serde(default)]
    pub from: u64,
    /// How many rows to read at most. Never more than [`MOST_ROWS`] are given.
    pub count: u64,
}

/// The most rows one answer holds.
pub const MOST_ROWS: u64 = 200;

/// A part of a list.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed<T> {
    pub rows: Vec<T>,
    /// How many rows stand before the first one.
    pub from: u64,
    /// How many rows the search and the filters leave.
    pub total: u64,
    /// How many rows there are without a search and filters.
    pub all: u64,
}

/// Names one flow, campaign or number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByName {
    pub name: String,
}

/// The lists of WhatsApp whose columns can be filtered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListName {
    Chats,
    Calls,
    Templates,
    /// The ready templates of Meta's library.
    ReadyTemplates,
    Flows,
    Campaigns,
    Links,
    AdGreetings,
    SignupLinks,
    Products,
    Payments,
}

/// Asks for the values a column holds, each with its count, for the menu of a filter. Only
/// rows that the search and the other filters leave are counted.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValuesOf {
    pub list: ListName,
    pub column: String,
    #[serde(default)]
    pub find: ListQuery,
}
