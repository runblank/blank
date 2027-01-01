//! The flows, which are forms inside WhatsApp, and what people filled in.

use blank_whatsapp::{Flow, FlowAnswer};
use serde::{Deserialize, Serialize};

use super::ListOf;

/// One flow as the list shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowLine {
    pub name: String,
    pub state: FlowState,
    /// The message it goes out with.
    pub text: String,
    /// The list its answers are saved in. Missing when they only stay in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers_go_to: Option<String>,
    pub questions: u32,
    pub sent: u64,
    pub answered: u64,
    pub edited_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowState {
    Draft,
    Published,
    /// Meta lets it through more slowly, because something in it fails.
    SlowedDown,
    /// Meta doesn't open it for anybody.
    Stopped,
    /// It was taken out of use. Who has it already can still fill it in.
    Deprecated,
}

/// One flow with everything that is known about it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowFound {
    pub flow: Flow,
    pub state: FlowState,
    /// Since when it stands like this.
    pub state_at: i64,
    /// Why Meta slowed it down or stopped it, in Meta's words. Otherwise what the owner's list
    /// doesn't have any more, so that answers can't go there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// That the owner's list insists on a column no question asks for, so that answers don't
    /// become rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_asked_for: Option<String>,
    /// It was made elsewhere with more in it than Blank knows, so it can be sent and not
    /// changed.
    #[serde(default)]
    pub fixed: bool,
    /// It was published before, also when what was changed since isn't.
    #[serde(default)]
    pub was_out: bool,
    pub sent: u64,
    pub answered: u64,
    pub edited_at: i64,
}

/// Asks for a part of what people filled in in one flow.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowAnswersOf {
    pub flow: String,
    pub list: ListOf,
}

/// What one person filled in.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowAnswerLine {
    pub chat: String,
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub at: i64,
    pub answers: Vec<FlowAnswer>,
    /// The row it was saved as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<SavedRow>,
}

/// A row in one of the owner's lists.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRow {
    /// The list's id.
    pub list: String,
    /// The list's name.
    pub name: String,
    pub key: blank_core::Json,
}
