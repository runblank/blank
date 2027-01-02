//! Pure Rust domain logic and metadata for the `blank` application.
//!
//! Keep non-UI models, persistence, and business rules here so they stay decoupled
//! from GPUI and compile quickly during iteration.

mod ai;
mod edit;
pub mod file_field;
mod find;
mod history;
mod list;
mod sheet;
mod sidebar;

mod block;
mod page;

mod today;
mod turn;

use serde::{Deserialize, Serialize};

pub use ai::SignInPage;
pub use ai::{
    AiChoice, AiSettings, AiSetup, AiStanding, AiState, FailedSetup, Named, Settings, SetupFailure,
    SetupStep,
};
pub use edit::{
    EditDecl, FieldKind, FieldSpec, Json, JsonMap, ListEdit, Origin, RowRef, parse_json,
};
pub use find::{Filter, ListQuery, SavedView, SortBy, ValueCount};
pub use history::{History, HistoryChange, HistoryEntry, HistoryWhat, HistoryWho};
pub use list::{
    BOARD_CARDS, BoardCardRow, BoardColumnPage, BoardPage, BoardView, CALENDAR_DAY_ITEMS,
    CALENDAR_MORE_ITEMS, CalendarAdd, CalendarAddEnd, CalendarDayPage, CalendarItemRow,
    CalendarPage, CalendarView, ColumnKind, ColumnRoom, DayMove, LinkMove, ListColumn, ListPage,
    ListViewKind, ListViews, SpanColumn, SpanMove, TimelinePage, TimelineRow, TimelineView,
    columns_that_fit,
};
pub use list::{ListLook, LookRefusal};
pub use sheet::{GroupAdd, Memory, Sheet, SheetField, SheetGroup, SheetRef, SheetRow};
pub use sidebar::{SidebarChange, SidebarGroup, SidebarMove, move_in_sidebar, sidebar_groups};

pub use block::{
    ActionButton, ActionEmail, ActionTemplate, ActionWhatsApp, AskField, Block, BlockRow,
    BoardCard, BoardColumn, BoardMove, CalendarItem, ChartColor, ChartPeriod, ChartSeries,
    ChartShape, ChartTarget, Open, RowsWhatsApp, TimelineBar, Tone,
};
pub use page::{Page, PageSummary};

pub use today::{
    Fact, ItemState, Moment, PLAIN_REFUSAL_PREFIX, PersonsStep, Proof, ProofLine, ProofTable,
    QuotePiece, TodayEmail, TodayItem, TodayLine, TourStep, WHOLE_REASON_PREFIX, keep_places,
    why_not,
};
pub use turn::{Turn, TurnFailure, TurnNewest, TurnPreview, TurnState, TurnStep, TurnTab};

/// Human-readable application name.
pub const APP_NAME: &str = "blank";

/// Reverse-DNS application identifier used by desktop environments.
pub const APP_ID: &str = "dev.blank.app";

/// Workspace crate version.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Metadata describing a single application window/workspace session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSession {
    window_number: usize,
}

impl WorkspaceSession {
    /// Creates a session for the given 1-based window number.
    pub fn new(window_number: usize) -> Self {
        Self {
            window_number: window_number.max(1),
        }
    }

    /// Returns the 1-based window number.
    pub fn window_number(&self) -> usize {
        self.window_number
    }

    /// Returns the display title for the window's title bar.
    pub fn window_title(&self) -> String {
        if self.window_number == 1 {
            APP_NAME.to_string()
        } else {
            format!("{APP_NAME} — Window {}", self.window_number)
        }
    }
}

/// What a window shows about a workspace besides Today's rows: its pages, its lists and the
/// day.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Workspace {
    /// The workspace's own pages, lowest `order` first.
    pub pages: Vec<PageSummary>,
    /// The workspace's own lists, lowest `order` first.
    pub lists: Vec<ListSummary>,
    /// The day as Today's title says it: `Friday, December 18`. `None` until it is known.
    pub day: Option<String>,
}

/// One of the processes a list is split into.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListScope {
    /// The process's name, as the list's rows hold it.
    pub name: String,
    /// How many of the list's rows belong to it.
    pub count: u64,
    /// The one line the list says beside its title while this process is shown. `None`
    /// when it says nothing.
    pub aside: Option<String>,
    /// The figures this process shows above the table. Empty when it shows none.
    #[serde(default)]
    pub tiles: Vec<Block>,
}

/// One list as the sidebar shows it. It has no derived `Debug`, so that the values a
/// saved view filters by are never printed by accident.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListSummary {
    /// Stays the same when the list is renamed.
    pub id: String,
    /// The name people see.
    pub name: String,
    /// How many rows the list holds. `None` when it could not be counted.
    pub count: Option<u64>,
    /// The one line the list says beside its title: `$312,400 open`. `None` when it says
    /// nothing.
    pub aside: Option<String>,
    /// The processes the list is split into, in order. Empty when it is not split.
    pub scopes: Vec<ListScope>,
    /// The figures the list shows above its table. Empty when it shows none.
    #[serde(default)]
    pub tiles: Vec<Block>,
    /// The views the list's comment saves for the person to pick.
    #[serde(default)]
    pub views: Vec<SavedView>,
    /// The group it stands under in the sidebar. `None` when it has none.
    #[serde(default)]
    pub group: Option<String>,
    /// Its place in the sidebar, lowest first. `None` when its comment gives none.
    #[serde(default)]
    pub order: Option<i64>,
}

impl std::fmt::Debug for ListSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListSummary")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("count", &self.count)
            .field("aside", &self.aside)
            .field("scopes", &self.scopes)
            .field("tiles", &self.tiles)
            .field("views", &self.views.len())
            .field("group", &self.group)
            .field("order", &self.order)
            .finish()
    }
}

/// Where a window is: on Today, on the scheduled actions, on one of the pages or in one of
/// the lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    #[default]
    Today,
    /// The actions that run at a time of their own.
    Scheduled,
    /// The id of a list.
    List(String),
    /// The id of a page.
    Page(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_window_uses_app_name() {
        let session = WorkspaceSession::new(1);
        assert_eq!(session.window_number(), 1);
        assert_eq!(session.window_title(), "blank");
    }

    #[test]
    fn zero_window_number_clamps_to_one() {
        let session = WorkspaceSession::new(0);
        assert_eq!(session.window_number(), 1);
        assert_eq!(session.window_title(), "blank");
    }

    #[test]
    fn subsequent_windows_include_index() {
        let session = WorkspaceSession::new(2);
        assert_eq!(session.window_title(), "blank — Window 2");
    }
}
