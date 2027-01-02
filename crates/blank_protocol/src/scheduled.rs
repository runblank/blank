//! What the calls about actions with a time are asked with and what they answer. Every time
//! is in seconds since 1970 (UTC).

use blank_core::Proof;
use serde::{Deserialize, Serialize};

/// One part of the Scheduled page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledPart {
    /// What runs at this moment, in the order it began.
    Running,
    /// What waits for its time, soonest first.
    Scheduled,
    /// What is over, newest first. It holds what couldn't be done as well.
    Completed,
}

/// Which actions to read. It has no `Debug`, so that a search text is never printed by
/// accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledOf {
    pub part: ScheduledPart,
    /// Words the action's name must hold. Empty: every action.
    #[serde(default)]
    pub find: String,
    /// The last row that was read: the answer goes on after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<ScheduledPlace>,
    /// How many rows to read at most.
    pub limit: u32,
}

/// Where a row stands in its part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledPlace {
    /// The row's time.
    pub at: i64,
    /// The row's id.
    pub id: i64,
}

/// Some actions of one part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledRows {
    #[serde(default)]
    pub rows: Vec<ScheduledRow>,
    /// How many match in all.
    #[serde(default)]
    pub count: u64,
}

/// Where an action with a time stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledState {
    Running,
    Scheduled,
    Completed,
    Failed,
}

/// One action with a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledRow {
    /// The same number the row has on Today.
    pub id: i64,
    pub name: String,
    pub state: ScheduledState,
    /// Scheduled: when it will run. Running: when it began. Completed and Failed: when it
    /// ended.
    pub at: i64,
    /// How many seconds late it began, when it was late.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late: Option<i64>,
    /// How far it is, while it runs and can say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

/// How far a running action is: `3 of 12 steps`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u32,
    pub of: u32,
    /// What is counted, in the plural.
    pub what: String,
}

/// What the person asked for, in their own words. It has no `Debug`, so that the words are
/// never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedWords {
    pub words: String,
    /// Who asked. `None`: the person who reads this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub at: i64,
}

/// One action with everything the page shows about it. It has no `Debug`, like the words it
/// holds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledAction {
    pub row: ScheduledRow,
    /// What it does, in a sentence or two.
    #[serde(default)]
    pub plan: String,
    /// Why it couldn't be done, ready to read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Whether trying again can help.
    #[serde(default)]
    pub again: bool,
    /// Whether it can be taken back.
    #[serde(default)]
    pub undo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<AskedWords>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<Proof>,
}

/// One action. `None` when this person has no action with a time and that number.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledFound {
    #[serde(default)]
    pub action: Option<ScheduledAction>,
}

/// Moves an action to another time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reschedule {
    /// The row's id.
    pub proposal: i64,
    /// The new time.
    pub at: i64,
}
