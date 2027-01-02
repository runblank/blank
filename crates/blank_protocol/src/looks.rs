//! What the calls for arranging a list's columns and the sidebar are asked with and answer.

use blank_core::{ListLook, Place};
use serde::{Deserialize, Serialize};

/// Asks to keep how a person arranged one list's columns for themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrange {
    /// The list's id.
    pub list: String,
    /// The whole look to put in place. An empty look removes the arrangement.
    pub look: ListLook,
}

/// Asks to put a list or a page somewhere else in the sidebar, for everybody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveInSidebar {
    /// The list or page that moves.
    pub what: Place,
    /// The group it goes to. `None`: to those without a group.
    #[serde(default)]
    pub group: Option<String>,
    /// The list or page of that group it goes in front of. `None`: to the end of the group.
    #[serde(default)]
    pub before: Option<Place>,
}

/// How arranging a list's columns or the sidebar went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arranged {
    /// True when it was kept.
    pub done: bool,
    /// One plain sentence for the person when it was refused.
    #[serde(default)]
    pub refusal: Option<String>,
}
