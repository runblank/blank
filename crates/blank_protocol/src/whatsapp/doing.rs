//! Running a function of WhatsApp. A button and an agent run the same one.

use blank_core::Json;
use blank_whatsapp::{Function, Refusal};
use serde::{Deserialize, Serialize};

/// Asks to run one function, or to check what it would do. It has no `Debug`, because of
/// the words and numbers it is run with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoOf {
    /// The function's name.
    pub name: String,
    /// What it takes.
    #[serde(default)]
    pub with: Json,
}

impl DoOf {
    /// Asks for the function `F`.
    pub fn of<F: Function>(with: &F::With) -> serde_json::Result<DoOf> {
        Ok(DoOf {
            name: F::NAME.to_owned(),
            with: serde_json::to_value(with)?,
        })
    }
}

/// What came of it: it was done, it would be done, or why not.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoneOr {
    /// What the function gives, once it is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<Json>,
    /// What it would do, when it was only checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub would: Option<Json>,
    /// Everything that stands in its way. Those that only warn stop nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refusal>,
}

impl DoneOr {
    /// Reads what the function `F` gave.
    pub fn gave<F: Function>(done: Json) -> serde_json::Result<F::Gives> {
        serde_json::from_value(done)
    }
}
