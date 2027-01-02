//! A turn: what a person asked the AI for, and what became of it. Plain data, filled in by
//! whatever keeps the turns.

use serde::{Deserialize, Serialize};

use crate::{ListSummary, PageSummary, SidebarGroup, sidebar_groups};

/// Where a turn stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnState {
    /// It waits for the AI to be free.
    Queued,
    /// The AI works on it.
    Running,
    /// The AI finished it.
    Completed,
    /// A person stopped it, or Blank closed before it was done.
    Stopped,
    /// It could not be done. The turn says why.
    Failed,
}

impl TurnState {
    /// Whether the turn is over.
    pub fn is_over(self) -> bool {
        matches!(
            self,
            TurnState::Completed | TurnState::Stopped | TurnState::Failed
        )
    }

    /// The state as the database and the wire write it.
    pub fn code(self) -> &'static str {
        match self {
            TurnState::Queued => "queued",
            TurnState::Running => "running",
            TurnState::Completed => "completed",
            TurnState::Stopped => "stopped",
            TurnState::Failed => "failed",
        }
    }

    /// Reads a state from its code. `None` for a code that is not one.
    pub fn from_code(code: &str) -> Option<TurnState> {
        match code {
            "queued" => Some(TurnState::Queued),
            "running" => Some(TurnState::Running),
            "completed" => Some(TurnState::Completed),
            "stopped" => Some(TurnState::Stopped),
            "failed" => Some(TurnState::Failed),
            _ => None,
        }
    }
}

/// Why a turn did not complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnFailure {
    /// The AI's program is not on this computer.
    NotInstalled,
    /// The AI is not signed in.
    NotSignedIn,
    /// The AI's plan allows no more work for now.
    Limit,
    /// The AI ended the turn with an error of its own.
    Agent,
    /// Blank closed before the turn was done.
    Restarted,
}

impl TurnFailure {
    /// The reason as the database and the wire write it.
    pub fn code(self) -> &'static str {
        match self {
            TurnFailure::NotInstalled => "not_installed",
            TurnFailure::NotSignedIn => "not_signed_in",
            TurnFailure::Limit => "limit",
            TurnFailure::Agent => "agent",
            TurnFailure::Restarted => "restarted",
        }
    }

    /// Reads a reason from its code. `None` for a code that is not one.
    pub fn from_code(code: &str) -> Option<TurnFailure> {
        match code {
            "not_installed" => Some(TurnFailure::NotInstalled),
            "not_signed_in" => Some(TurnFailure::NotSignedIn),
            "limit" => Some(TurnFailure::Limit),
            "agent" => Some(TurnFailure::Agent),
            "restarted" => Some(TurnFailure::Restarted),
            _ => None,
        }
    }
}

/// One step of a turn's plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnStep {
    /// The step's name, in a few plain words for the person.
    pub name: String,
    /// Whether the step is done.
    pub done: bool,
}

/// One list or page the sidebar would have for a workspace a turn's preview shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnTab {
    /// Stays the same when the list or page is renamed.
    pub id: String,
    /// The name people see.
    pub name: String,
    /// The group it would stand under. `None` when it has none.
    #[serde(default)]
    pub group: Option<String>,
    /// Its place in the sidebar, lowest first. `None` when its comment gives none.
    #[serde(default)]
    pub order: Option<i64>,
}

/// The newest list or page of a turn's preview, and what it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TurnNewest {
    /// The newest list: its id and the words above its columns, in order.
    List { id: String, columns: Vec<String> },
    /// The newest page: its id and how many blocks each of its rows holds, top to bottom.
    Page { id: String, rows: Vec<usize> },
}

/// How the workspace would look after the parts of a turn's change that passed so far.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnPreview {
    /// The lists the workspace would have, in the order the top bar shows them.
    pub lists: Vec<TurnTab>,
    /// The pages it would have, in the same way.
    pub pages: Vec<TurnTab>,
    /// The newest list or page, when there is one.
    pub newest: Option<TurnNewest>,
}

impl TurnPreview {
    /// The sidebar the workspace would have.
    pub fn sidebar(&self) -> Vec<SidebarGroup> {
        let lists = self.lists.iter().cloned().map(|list| ListSummary {
            id: list.id,
            name: list.name,
            group: list.group,
            order: list.order,
            ..ListSummary::default()
        });
        let pages = self.pages.iter().cloned().map(|page| PageSummary {
            id: page.id,
            name: page.name,
            group: page.group,
            order: page.order,
        });
        sidebar_groups(&lists.collect::<Vec<_>>(), &pages.collect::<Vec<_>>())
    }
}

/// One turn: what a person asked the AI for, and what became of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub id: i64,
    /// The conversation it belongs to. A later turn in the same thread goes on where this
    /// one stopped.
    pub thread: i64,
    pub state: TurnState,
    /// When the AI began to work on it, in seconds since 1970 (UTC). `None` while the turn
    /// still waits its own turn.
    pub started: Option<u64>,
    /// When the AI last showed a sign of life, in seconds since 1970 (UTC), while the turn
    /// is quiet, and nothing otherwise.
    pub quiet: Option<u64>,
    /// The AI's plan for the turn, in order. Empty when the AI gave none.
    pub steps: Vec<TurnStep>,
    /// How the workspace would look after the parts tried so far. Kept by the server
    /// only, like the steps.
    #[serde(default)]
    pub preview: Option<Box<TurnPreview>>,
    /// What the AI is doing right now, as a short code such as `read`. Only while it runs.
    pub activity: Option<String>,
    /// The AI's last words, once it completed.
    pub summary: Option<String>,
    /// Why it did not complete, when there is a reason. A turn a person stopped has none.
    pub failure: Option<TurnFailure>,
    /// The same in the AI's own words, when it gave any.
    pub error: Option<String>,
}

impl Turn {
    /// Keeps what only the server knows from `known`, the turn it held before. The
    /// database keeps none of it.
    pub fn keep_server_side(&mut self, known: &Turn) {
        self.started = self.started.or(known.started);
        self.quiet = self.quiet.or(known.quiet);
        if self.steps.is_empty() {
            self.steps = known.steps.clone();
        }
        if self.preview.is_none() {
            self.preview = known.preview.clone();
        }
    }

    /// Replaces the plan with `names`, keeping the tick of a step whose name was done
    /// before. All other steps are not done.
    pub fn set_plan(&mut self, names: Vec<String>) {
        let old = std::mem::take(&mut self.steps);
        self.steps = names
            .into_iter()
            .map(|name| {
                let done = old.iter().any(|step| step.done && step.name == name);
                TurnStep { name, done }
            })
            .collect();
    }
}
