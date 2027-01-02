//! A list as a window shows it. Plain data, filled in by whatever reads the workspace.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{BoardMove, Json, ListEdit, RowsWhatsApp, SheetRef};

/// Which of a list's views a person is looking at: its columns, a board, a calendar or a
/// timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListViewKind {
    /// The list's columns, the default.
    #[default]
    List,
    /// The board.
    Board,
    /// The calendar.
    Calendar,
    /// The timeline.
    Timeline,
}

/// The views a list's comment declares for a person to switch between besides its
/// columns: a board, a calendar and a timeline, each with the columns it reads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListViews {
    /// The board view, when the comment declares one.
    #[serde(default)]
    pub board: Option<BoardView>,
    /// The calendar view, when the comment declares one.
    #[serde(default)]
    pub calendar: Option<CalendarView>,
    /// The timeline view, when the comment declares one.
    #[serde(default)]
    pub timeline: Option<TimelineView>,
}

/// How a list's board is made: the column its columns come from, and up to three lines
/// of a card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardView {
    /// The view column whose values make the board's columns.
    pub by: String,
    /// The line that names a card, when the comment names a column.
    #[serde(default)]
    pub name: Option<String>,
    /// The line under a card's name, when the comment names a column.
    #[serde(default)]
    pub detail: Option<String>,
    /// The line that shows an amount, when the comment names a column.
    #[serde(default)]
    pub amount: Option<String>,
}

/// How a list's calendar is made: the day column and up to two lines of an item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarView {
    /// The view column that holds a day or a day and a time.
    pub day: String,
    /// The view column that holds the day an item ends, when the comment names one.
    #[serde(default)]
    pub end: Option<String>,
    /// The line that names an item, when the comment names a column.
    #[serde(default)]
    pub name: Option<String>,
    /// The line under an item's name, when the comment names a column.
    #[serde(default)]
    pub detail: Option<String>,
}

/// How a list's timeline is made: the start and end columns and up to two lines of a bar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineView {
    /// The view column that holds a day or a day and a time.
    pub start: String,
    /// The view column that holds the day the bar ends, when the comment names one.
    #[serde(default)]
    pub end: Option<String>,
    /// The line that names a bar, when the comment names a column.
    #[serde(default)]
    pub name: Option<String>,
    /// The line under a bar's name, when the comment names a column.
    #[serde(default)]
    pub detail: Option<String>,
    /// The view column that holds the key of a row this row comes after, when the
    /// comment names one.
    #[serde(default)]
    pub after: Option<String>,
}

/// A non-empty JSON string, as a view names a column.
fn view_text(value: Option<&Json>) -> Option<String> {
    match value {
        Some(Json::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

impl ListViews {
    /// Reads a list's `"show_as"` setting leniently. A view without its needed column, or
    /// with one that is not text, is left out; a view it does not know is skipped.
    pub fn read(value: Option<&Json>) -> ListViews {
        let Some(Json::Object(views)) = value else {
            return ListViews::default();
        };
        let board = views.get("board").and_then(|value| {
            let Json::Object(board) = value else {
                return None;
            };
            Some(BoardView {
                by: view_text(board.get("by"))?,
                name: view_text(board.get("name")),
                detail: view_text(board.get("detail")),
                amount: view_text(board.get("amount")),
            })
        });
        let calendar = views.get("calendar").and_then(|value| {
            let Json::Object(calendar) = value else {
                return None;
            };
            Some(CalendarView {
                day: view_text(calendar.get("day"))?,
                end: view_text(calendar.get("end")),
                name: view_text(calendar.get("name")),
                detail: view_text(calendar.get("detail")),
            })
        });
        let timeline = views.get("timeline").and_then(|value| {
            let Json::Object(timeline) = value else {
                return None;
            };
            Some(TimelineView {
                start: view_text(timeline.get("start"))?,
                end: view_text(timeline.get("end")),
                name: view_text(timeline.get("name")),
                detail: view_text(timeline.get("detail")),
                after: view_text(timeline.get("after")),
            })
        });
        ListViews {
            board,
            calendar,
            timeline,
        }
    }

    /// Whether the list has `view`: always the list, and a board, calendar or timeline
    /// only when the comment declares one.
    pub fn has(&self, view: ListViewKind) -> bool {
        match view {
            ListViewKind::List => true,
            ListViewKind::Board => self.board.is_some(),
            ListViewKind::Calendar => self.calendar.is_some(),
            ListViewKind::Timeline => self.timeline.is_some(),
        }
    }

    /// The views whose named columns the list has. `columns` holds each column's name
    /// and whether it is a day: a date or a day with a time. A board or calendar that
    /// names a column not there is left out, as is a calendar whose `"day"` is not a
    /// day.
    pub fn on_columns(&self, columns: &[(String, bool)]) -> ListViews {
        ListViews {
            board: self
                .board
                .as_ref()
                .filter(|board| {
                    has_column(columns, &board.by)
                        && board
                            .name
                            .as_deref()
                            .is_none_or(|name| has_column(columns, name))
                        && board
                            .detail
                            .as_deref()
                            .is_none_or(|name| has_column(columns, name))
                        && board
                            .amount
                            .as_deref()
                            .is_none_or(|name| has_column(columns, name))
                })
                .cloned(),
            calendar: self
                .calendar
                .as_ref()
                .filter(|calendar| {
                    has_day_column(columns, &calendar.day)
                        && calendar
                            .name
                            .as_deref()
                            .is_none_or(|name| has_column(columns, name))
                        && calendar
                            .detail
                            .as_deref()
                            .is_none_or(|name| has_column(columns, name))
                })
                .cloned()
                .map(|mut calendar| {
                    if calendar
                        .end
                        .as_deref()
                        .is_some_and(|end| !has_day_column(columns, end))
                    {
                        calendar.end = None;
                    }
                    calendar
                }),
            timeline: self.timeline.as_ref().and_then(|timeline| {
                if !has_day_column(columns, &timeline.start)
                    || timeline
                        .name
                        .as_deref()
                        .is_some_and(|name| !has_column(columns, name))
                    || timeline
                        .detail
                        .as_deref()
                        .is_some_and(|detail| !has_column(columns, detail))
                {
                    return None;
                }
                let mut timeline = timeline.clone();
                if timeline
                    .end
                    .as_deref()
                    .is_some_and(|end| !has_day_column(columns, end))
                {
                    timeline.end = None;
                }
                if timeline
                    .after
                    .as_deref()
                    .is_some_and(|after| !has_column(columns, after))
                {
                    timeline.after = None;
                }
                Some(timeline)
            }),
        }
    }
}

/// Whether `columns` holds `name`.
fn has_column(columns: &[(String, bool)], name: &str) -> bool {
    columns.iter().any(|(column, _)| column == name)
}

/// Whether `columns` holds `name` as a day: a date or a day with a time.
fn has_day_column(columns: &[(String, bool)], name: &str) -> bool {
    columns.iter().any(|(column, day)| column == name && *day)
}

/// How a person arranged a list for themselves: its columns, the view they chose and how
/// many rows a page holds. Empty means the list as it was built. A column is always named
/// by the view's own column name, never by a label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListLook {
    /// The view's own column names in the order to show them.
    #[serde(default)]
    pub order: Vec<String>,
    /// The view's own column names the person hid.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// The name the person gave a column, by the view's own column name.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// The view the person last chose for this list. `List` when they chose none.
    #[serde(default)]
    pub view: ListViewKind,
    /// How many rows a page of the list holds, one of [`ListLook::PAGE_SIZES`].
    #[serde(
        default = "default_page_rows",
        skip_serializing_if = "is_default_page_rows"
    )]
    pub per_page: u32,
}

/// The rows a list page holds when the person chose no other number.
fn default_page_rows() -> u32 {
    ListLook::PAGE_ROWS
}

/// Whether `rows` is the number a page holds unless the person chose otherwise.
fn is_default_page_rows(rows: &u32) -> bool {
    *rows == ListLook::PAGE_ROWS
}

impl Default for ListLook {
    fn default() -> Self {
        Self {
            order: Vec::new(),
            hidden: Vec::new(),
            labels: BTreeMap::new(),
            view: ListViewKind::List,
            per_page: ListLook::PAGE_ROWS,
        }
    }
}

/// Why a look could not be put in place; one plain sentence for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookRefusal {
    /// Every column would be hidden.
    AllHidden,
    /// Two columns the person sees would stand under one name.
    SameName,
}

impl LookRefusal {
    /// The one plain sentence the person reads.
    pub fn sentence(self) -> &'static str {
        match self {
            LookRefusal::AllHidden => "A list needs at least one column.",
            LookRefusal::SameName => "Another column already has that name.",
        }
    }

    /// A short fixed word for a log line.
    pub fn kind(self) -> &'static str {
        match self {
            LookRefusal::AllHidden => "all_hidden",
            LookRefusal::SameName => "same_name",
        }
    }
}

impl ListLook {
    /// The rows a list page holds when the person chose no other number.
    pub const PAGE_ROWS: u32 = 50;
    /// The numbers of rows a page may hold.
    pub const PAGE_SIZES: [u32; 4] = [25, 50, 100, 200];

    /// `rows` when it is a number a page may hold, or the default number otherwise.
    pub fn page_rows(rows: u32) -> u32 {
        if Self::PAGE_SIZES.contains(&rows) {
            rows
        } else {
            Self::PAGE_ROWS
        }
    }

    /// Whether the person has not arranged this list at all.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
            && self.hidden.is_empty()
            && self.labels.is_empty()
            && self.view == ListViewKind::List
            && self.per_page == Self::PAGE_ROWS
    }

    /// The name a column stands under, which is the person's own name or its own name.
    pub fn label_of(&self, column: &str) -> String {
        self.labels
            .get(column)
            .cloned()
            .unwrap_or_else(|| column.to_string())
    }

    /// The look with only the columns the view has now, labels trimmed and cut at 60
    /// characters. A column that has gone is forgotten without a word.
    pub fn clean(&self, columns: &[String]) -> ListLook {
        let mut order = Vec::new();
        for name in &self.order {
            if columns.contains(name) && !order.contains(name) {
                order.push(name.clone());
            }
        }
        let mut hidden = Vec::new();
        for name in &self.hidden {
            if columns.contains(name) && !hidden.contains(name) {
                hidden.push(name.clone());
            }
        }
        let mut labels = BTreeMap::new();
        for (column, label) in &self.labels {
            if !columns.contains(column) {
                continue;
            }
            let label: String = label.trim().chars().take(60).collect();
            if label.is_empty() || label == *column {
                continue;
            }
            labels.insert(column.clone(), label);
        }
        ListLook {
            order,
            hidden,
            labels,
            view: self.view,
            per_page: Self::page_rows(self.per_page),
        }
    }

    /// The indices of the view's shown columns in the order the person sees them, without
    /// the hidden ones. A column the look does not place comes after the placed ones, in
    /// the view's order.
    pub fn shown(&self, columns: &[String]) -> Vec<usize> {
        let mut shown: Vec<usize> = Vec::new();
        for name in &self.order {
            if self.hidden.contains(name) {
                continue;
            }
            if let Some(index) = columns.iter().position(|column| column == name)
                && !shown.contains(&index)
            {
                shown.push(index);
            }
        }
        for (index, name) in columns.iter().enumerate() {
            if !self.hidden.contains(name) && !shown.contains(&index) {
                shown.push(index);
            }
        }
        shown
    }

    /// The look as JSON, for keeping in Blank's own table.
    pub fn to_json(&self) -> Result<Json, serde_json::Error> {
        serde_json::to_value(self)
    }

    /// Reads a look from JSON leniently, giving the empty look when it is not one.
    pub fn from_json(value: Option<&Json>) -> ListLook {
        let Some(Json::Object(object)) = value else {
            return ListLook::default();
        };
        let names = |key: &str| -> Vec<String> {
            match object.get(key) {
                Some(Json::Array(items)) => items
                    .iter()
                    .filter_map(|item| match item {
                        Json::String(text) if !text.is_empty() => Some(text.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            }
        };
        let mut labels = BTreeMap::new();
        if let Some(Json::Object(named)) = object.get("labels") {
            for (column, label) in named {
                if let Json::String(label) = label
                    && !column.is_empty()
                    && !label.is_empty()
                {
                    labels.insert(column.clone(), label.clone());
                }
            }
        }
        let view = match object.get("view") {
            Some(Json::String(name)) if name == "board" => ListViewKind::Board,
            Some(Json::String(name)) if name == "calendar" => ListViewKind::Calendar,
            Some(Json::String(name)) if name == "timeline" => ListViewKind::Timeline,
            _ => ListViewKind::List,
        };
        let per_page = match object.get("per_page") {
            Some(Json::Number(number)) => number
                .as_u64()
                .and_then(|rows| u32::try_from(rows).ok())
                .map(ListLook::page_rows)
                .unwrap_or(ListLook::PAGE_ROWS),
            _ => ListLook::PAGE_ROWS,
        };
        ListLook {
            order: names("order"),
            hidden: names("hidden"),
            labels,
            view,
            per_page,
        }
    }

    /// The look with a chosen view the list does not have set back to the list.
    pub fn clean_views(&self, views: &ListViews) -> ListLook {
        let mut look = self.clone();
        if !views.has(look.view) {
            look.view = ListViewKind::List;
        }
        look
    }

    /// Cleans the look against the view's columns and checks that the arrangement can be
    /// used: not every column hidden, and no two columns the person sees under one name.
    pub fn arrange(&self, columns: &[String]) -> Result<ListLook, LookRefusal> {
        let cleaned = self.clean(columns);
        if columns.iter().all(|column| cleaned.hidden.contains(column)) {
            return Err(LookRefusal::AllHidden);
        }
        let mut names = HashSet::new();
        for column in columns {
            if cleaned.hidden.contains(column) {
                continue;
            }
            if !names.insert(cleaned.label_of(column)) {
                return Err(LookRefusal::SameName);
            }
        }
        Ok(cleaned)
    }
}

/// What a column holds, which decides how the window lays it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    #[default]
    Text,
    Number,
    Date,
    /// Yes or no.
    Flag,
}

/// One column of a list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListColumn {
    /// The column's own name, which is also what people see above it unless they gave it
    /// another name in their look.
    pub name: String,
    /// What stands above the column: the person's own name for it, or its own name.
    #[serde(default)]
    pub label: String,
    pub kind: ColumnKind,
    /// The kind of sheet a cell in this column opens, if it opens one.
    pub sheet: Option<String>,
    /// How wide the AI said this column is, in pixels. `None` when it said nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// The share of what the fixed columns leave that the AI gave this column. `None`
    /// when it said nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<f32>,
    /// Where the AI said the column's content sits: `left`, `right` or `center`. `None`
    /// when it said nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    /// The AI's layout of the new-row form, as its comment wrote it. Carried on the
    /// first column the person sees; `None` on the others and when the list has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Json>,
}

/// Part of a list's rows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListPage {
    pub columns: Vec<ListColumn>,
    /// One entry per row, one cell per column. A cell is text ready to show, or `None` when it is empty.
    pub rows: Vec<Vec<Option<String>>>,
    /// For each row, one entry per column: the key of the sheet that cell opens, if it
    /// opens one. May be empty when no cell opens anything.
    pub keys: Vec<Vec<Option<String>>>,
    /// What a person may change by hand in the list. `None` when it declares nothing.
    #[serde(default)]
    pub edit: Option<ListEdit>,
    /// For each row, its key object: every column of its table's primary key and its
    /// value. Empty when the list declares nothing.
    #[serde(default)]
    pub row_keys: Vec<serde_json::Value>,
    /// How many rows match in all, before `limit` and `offset`. Given when a search or
    /// filters were given.
    #[serde(default)]
    pub matching: Option<u64>,
    /// How the person arranged this list's columns for themselves, cleaned to the columns
    /// the view has now. Empty when they never arranged it.
    #[serde(default)]
    pub look: ListLook,
    /// The views the list's comment declares besides its columns. Empty when it declares
    /// none.
    #[serde(default)]
    pub views: Box<ListViews>,
    /// What each row offers on WhatsApp, when the list's settings give the rows a button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whatsapp: Option<RowsWhatsApp>,
}

/// How many cards each column of a list's board reads at first, and how many more a
/// click reads.
pub const BOARD_CARDS: u32 = 50;

/// A board's rows, as the window draws it: the board's columns in order, each with its
/// true count and its first cards, and how a card may be moved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardPage {
    /// The board's columns in order. Values include the ones no row holds, and the
    /// column of rows with no value comes first when it has rows.
    #[serde(default)]
    pub columns: Vec<BoardColumnPage>,
    /// How to move a card, when a person may. `None` when a card may not be moved.
    #[serde(default)]
    pub move_to: Option<BoardMove>,
}

/// One column of a list's board, read on its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardColumnPage {
    /// The value of the board's `by` column for rows in this column; `None` for rows with
    /// no value.
    #[serde(default)]
    pub value: Option<String>,
    /// How many rows of the list fall in this column under the process, search and
    /// filters.
    #[serde(default)]
    pub count: u64,
    /// The cards read for this column, in the list's order.
    #[serde(default)]
    pub cards: Vec<BoardCardRow>,
}

/// One card of a list's board, from one row of its list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardCardRow {
    /// The value of the board's `by` column, or `None` when the row has no value.
    #[serde(default)]
    pub column: Option<String>,
    /// What names the card: the board's `name` column, or the list's first column.
    pub name: String,
    /// What stands under the name, or empty.
    #[serde(default)]
    pub detail: String,
    /// The amount line, or empty.
    #[serde(default)]
    pub amount: String,
    /// The row's key object for a change by hand, when the list declares its rows.
    #[serde(default)]
    pub row_key: Option<Json>,
    /// What a click on the card opens, as a click on the row in the list opens it.
    #[serde(default)]
    pub opens: Option<SheetRef>,
}

/// How many items a calendar day of a month reads at first.
pub const CALENDAR_DAY_ITEMS: u32 = 8;
/// How many more items of a calendar day a click reads, and how many an opened day shows
/// at first.
pub const CALENDAR_MORE_ITEMS: u32 = 50;

/// A calendar's days, as the window draws it: each day in the span with its true count
/// and its first items, and how an item may be moved or a row added from a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarPage {
    /// The days that hold rows, each with its count and first items.
    #[serde(default)]
    pub days: Vec<CalendarDayPage>,
    /// How to move an item to another day, when a person may.
    #[serde(default)]
    pub move_day: Option<DayMove>,
    /// The new-row form's day field, when a row may be added from a day.
    #[serde(default)]
    pub add: Option<CalendarAdd>,
}

/// One day of a list's calendar, read on its own: how many rows cover the day and its
/// first items in the calendar's order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarDayPage {
    /// The day as `YYYY-MM-DD`.
    pub day: String,
    /// How many rows cover the day under the process, search and filters.
    #[serde(default)]
    pub count: u64,
    /// The day's first items, in the calendar's order.
    #[serde(default)]
    pub items: Vec<CalendarItemRow>,
}

/// One item of a list's calendar, from one row of its list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarItemRow {
    /// The day as `YYYY-MM-DD`.
    pub day: String,
    /// The time of day as the list writes it, when the column holds a time.
    #[serde(default)]
    pub time: Option<String>,
    /// Minutes after midnight of `time`, when there is a time.
    #[serde(default)]
    pub minute: Option<u16>,
    /// The day the item ends as `YYYY-MM-DD`, when the calendar has an end and it is set.
    #[serde(default)]
    pub end_day: Option<String>,
    /// The end's time of day as the list writes it, when the end column holds a time.
    #[serde(default)]
    pub end_time: Option<String>,
    /// Minutes after midnight of `end_time`, when there is one.
    #[serde(default)]
    pub end_minute: Option<u16>,
    /// What names the item: the calendar's `name` column, or the list's first column.
    pub name: String,
    /// What stands under the name, or empty.
    #[serde(default)]
    pub detail: String,
    /// The row's key object for a change by hand, when the list declares its rows.
    #[serde(default)]
    pub row_key: Option<Json>,
    /// What a click on the item opens, as a click on the row in the list opens it.
    #[serde(default)]
    pub opens: Option<SheetRef>,
}

/// How moving an item to another day changes its row: the table and column to set, and
/// whether the column holds a time of day to keep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayMove {
    /// The table a row of the list is.
    pub table: String,
    /// The table column that holds the day.
    pub column: String,
    /// Whether the column holds a time of day as well as a day.
    pub time: bool,
    /// The table column that holds the end, when the calendar has one and `"edit"`
    /// names it.
    #[serde(default)]
    pub end: Option<SpanColumn>,
}

/// The field of a list's new-row form that holds a day, for adding a row from a calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarAdd {
    /// The field's name in the new-row form: the list's view column name.
    pub field: String,
    /// The table column the field writes.
    pub column: String,
    /// Whether the day field holds a time of day as well as a day.
    #[serde(default)]
    pub time: bool,
    /// The end field of the new-row form, when the calendar's end column is one.
    #[serde(default)]
    pub end: Option<CalendarAddEnd>,
}

/// The new-row form's end field, for adding a row from a calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarAddEnd {
    /// The field's name in the new-row form: the list's view column name.
    pub field: String,
    /// The table column the field writes.
    pub column: String,
    /// Whether the end field holds a time of day as well as a day.
    pub time: bool,
}

/// One table column a view writes to hold a day, and whether it holds a time of day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanColumn {
    /// The table column behind the view's column.
    pub column: String,
    /// Whether the column holds a time of day as well as a day.
    pub time: bool,
}

/// A timeline's rows, as the window draws it: one bar per row, and how a bar may be
/// moved or a row linked to another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelinePage {
    /// One entry per row the call reads, at most 500.
    #[serde(default)]
    pub rows: Vec<TimelineRow>,
    /// How to move or stretch a bar, when a person may. `None` when nothing may be dragged.
    #[serde(default)]
    pub move_span: Option<SpanMove>,
    /// How to link a row to the one before it, when a person may.
    #[serde(default)]
    pub link: Option<LinkMove>,
    /// How many rows match in all (touching the days read, when a stretch is read),
    /// when more than `rows` holds.
    #[serde(default)]
    pub total: Option<u64>,
}

/// One bar of a list's timeline, from one row of its list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineRow {
    /// The row's own key value as text, when the list's `"rows"` key has one column.
    #[serde(default)]
    pub id: Option<String>,
    /// The start day as `YYYY-MM-DD`, or `None` when the cell is empty.
    #[serde(default)]
    pub start: Option<String>,
    /// The start's time of day as the list writes it, when the start column holds a time.
    #[serde(default)]
    pub start_time: Option<String>,
    /// The end day as `YYYY-MM-DD`, or `None` without an end column or when empty.
    #[serde(default)]
    pub end: Option<String>,
    /// The end's time of day as the list writes it, when the end column holds a time.
    #[serde(default)]
    pub end_time: Option<String>,
    /// What names the bar: the timeline's `name` column, or the list's first column.
    pub name: String,
    /// What stands under the name, or empty.
    #[serde(default)]
    pub detail: String,
    /// The ids of the rows this one comes after, in order, or empty.
    #[serde(default)]
    pub after: Vec<String>,
    /// The row's key object for a change by hand, when the list declares its rows.
    #[serde(default)]
    pub row_key: Option<Json>,
    /// What a click on the bar opens, as a click on the row in the list opens it.
    #[serde(default)]
    pub opens: Option<SheetRef>,
}

/// How moving or stretching a bar changes its row: the table and the columns to set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanMove {
    /// The table a row of the list is.
    pub table: String,
    /// The start column, when `"edit"` names it.
    #[serde(default)]
    pub start: Option<SpanColumn>,
    /// The end column, when the timeline has an end and `"edit"` names it.
    #[serde(default)]
    pub end: Option<SpanColumn>,
}

/// How linking a row to an earlier one changes its row: the table and column to set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkMove {
    /// The table a row of the list is.
    pub table: String,
    /// The table column behind the timeline's `after` column.
    pub column: String,
}

/// How much room a column asks for across the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColumnRoom {
    /// Room for about this many characters.
    Fixed(u32),
    /// A width in pixels.
    Pixels(f32),
    /// A share of whatever the fixed columns leave over.
    Share(f32),
}

/// Room between two columns, in characters.
const BETWEEN: u32 = 3;
/// Room at the two edges of a row, in characters.
const EDGES: u32 = 4;
/// How many of a list's rows its column rooms are worked out from. Rows that are added
/// later must not move the columns.
const ROOM_ROWS: usize = 500;

impl ColumnRoom {
    /// The least room the column reads well in, in characters.
    fn least(self) -> u32 {
        match self {
            ColumnRoom::Fixed(chars) => chars,
            ColumnRoom::Pixels(width) => (width / 8.0).ceil().max(1.0) as u32,
            ColumnRoom::Share(share) => (share * 14.0).round().clamp(15.0, 24.0) as u32,
        }
    }
}

/// Which columns to show when there is room for about `chars` characters across. The
/// columns in `always` stay whatever the room. Of the others, the ones furthest along
/// are left out first, and only as many as it takes.
pub fn columns_that_fit(rooms: &[ColumnRoom], always: &[Option<usize>], chars: u32) -> Vec<bool> {
    let mut shown = vec![true; rooms.len()];
    for index in (0..rooms.len()).rev() {
        let needed = EDGES
            + rooms
                .iter()
                .zip(&shown)
                .filter(|(_, shown)| **shown)
                .map(|(room, _)| room.least() + BETWEEN)
                .sum::<u32>();
        if needed <= chars {
            break;
        }
        if !always.contains(&Some(index)) {
            shown[index] = false;
        }
    }
    shown
}

impl ListPage {
    /// The sheet a cell opens, if it opens one.
    pub fn opens(&self, row: usize, column: usize) -> Option<SheetRef> {
        let kind = self.columns.get(column)?.sheet.as_ref()?;
        let key = self.keys.get(row)?.get(column)?.as_ref()?;
        Some(SheetRef {
            kind: kind.clone(),
            key: key.clone(),
        })
    }

    /// Adds the rows that follow these. Returns false, and adds nothing, when `more` does
    /// not have the same columns.
    pub fn append(&mut self, more: ListPage) -> bool {
        if more.columns != self.columns || more.look != self.look || more.views != self.views {
            return false;
        }
        // `keys` may be shorter than `rows`. Line them up, so the new keys stay with the new rows.
        let keep_row_keys = !self.row_keys.is_empty() || !more.row_keys.is_empty();
        self.keys.resize(self.rows.len(), Vec::new());
        if let (Some(here), Some(more)) = (&mut self.whatsapp, more.whatsapp) {
            here.rows.resize(self.rows.len(), None);
            here.rows.extend(more.rows);
        }
        if keep_row_keys {
            self.row_keys
                .resize(self.rows.len(), serde_json::Value::Null);
        }
        self.rows.extend(more.rows);
        self.keys.extend(more.keys);
        if keep_row_keys {
            self.row_keys.extend(more.row_keys);
            self.row_keys
                .resize(self.rows.len(), serde_json::Value::Null);
        } else {
            self.row_keys.clear();
        }
        true
    }

    /// The column that names each row: the first one that holds text.
    pub fn name_column(&self) -> Option<usize> {
        self.columns
            .iter()
            .position(|column| column.kind == ColumnKind::Text)
    }

    /// The column whose figure always stays on screen: the last one that holds a number.
    pub fn figure_column(&self) -> Option<usize> {
        self.columns
            .iter()
            .rposition(|column| column.kind == ColumnKind::Number)
    }

    /// How many characters the longest text of each column has, in the order of `columns`.
    /// The words above the column count too.
    pub fn longest(&self) -> Vec<usize> {
        self.columns
            .iter()
            .enumerate()
            .map(|(i, column)| {
                let name_len = column.label.chars().count();
                self.rows
                    .iter()
                    .take(ROOM_ROWS)
                    .filter_map(|row| row.get(i)?.as_ref())
                    .map(|text| text.chars().count())
                    .max()
                    .unwrap_or(0)
                    .max(name_len)
            })
            .collect()
    }

    /// How much room each column asks for, in the order of `columns`. Only the first rows
    /// count, so the columns stay where they are when more rows are added.
    pub fn rooms(&self) -> Vec<ColumnRoom> {
        let name_column = self.name_column();
        self.columns
            .iter()
            .zip(self.longest())
            .enumerate()
            .map(|(i, (column, longest))| {
                if let Some(width) = column.width
                    && width > 0.0
                {
                    return ColumnRoom::Pixels(width);
                }
                if let Some(grow) = column.grow
                    && grow > 0.0
                {
                    return ColumnRoom::Share(grow);
                }
                let name_len = column.label.chars().count();
                if name_column == Some(i) {
                    ColumnRoom::Share(1.3)
                } else {
                    match column.kind {
                        ColumnKind::Number => ColumnRoom::Fixed(longest.clamp(8, 16) as u32),
                        ColumnKind::Date => ColumnRoom::Fixed(longest.clamp(8, 18) as u32),
                        ColumnKind::Flag => ColumnRoom::Fixed(name_len.clamp(4, 12) as u32),
                        ColumnKind::Text if longest <= 14 => {
                            ColumnRoom::Fixed(longest.max(6) as u32)
                        }
                        ColumnKind::Text => ColumnRoom::Share(longest.min(48) as f32 / 14.0),
                    }
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_cleans_and_checks_the_arrangement() {
        let columns: Vec<String> = ["Stage", "Owner", "Type", "Value"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let look = ListLook {
            order: vec![
                "Owner".to_string(),
                "Gone".to_string(),
                "Owner".to_string(),
                "Type".to_string(),
            ],
            hidden: vec!["Type".to_string(), "Missing".to_string()],
            labels: BTreeMap::from([
                ("Owner".to_string(), "  Assigned to  ".to_string()),
                ("Stage".to_string(), "Stage".to_string()),
                ("Gone".to_string(), "X".to_string()),
                ("Value".to_string(), " ".to_string()),
            ]),
            ..Default::default()
        };
        let cleaned = look.clean(&columns);
        assert_eq!(cleaned.order, vec!["Owner", "Type"]);
        assert_eq!(cleaned.hidden, vec!["Type"]);
        assert_eq!(
            cleaned.labels,
            BTreeMap::from([("Owner".to_string(), "Assigned to".to_string())])
        );
        assert_eq!(cleaned.label_of("Owner"), "Assigned to");
        assert_eq!(cleaned.label_of("Stage"), "Stage");
        assert_eq!(cleaned.shown(&columns), vec![1, 0, 3]);

        let odd_page = ListLook {
            per_page: 30,
            ..ListLook::default()
        };
        assert_eq!(odd_page.clean(&columns).per_page, ListLook::PAGE_ROWS);
        let chose_page = ListLook {
            per_page: 25,
            ..ListLook::default()
        };
        assert!(!chose_page.is_empty());
        assert_eq!(
            ListLook::from_json(Some(&serde_json::json!({"per_page": 25}))).per_page,
            25
        );
        assert_eq!(
            ListLook::from_json(Some(&serde_json::json!({"per_page": "many"}))).per_page,
            ListLook::PAGE_ROWS
        );

        let long = ListLook {
            labels: BTreeMap::from([("Owner".to_string(), "x".repeat(70))]),
            ..ListLook::default()
        };
        assert_eq!(long.clean(&columns).labels["Owner"].chars().count(), 60);

        let all_hidden = ListLook {
            hidden: columns.clone(),
            ..ListLook::default()
        };
        assert_eq!(all_hidden.arrange(&columns), Err(LookRefusal::AllHidden));
        let same_name = ListLook {
            labels: BTreeMap::from([("Owner".to_string(), "Stage".to_string())]),
            ..ListLook::default()
        };
        assert_eq!(same_name.arrange(&columns), Err(LookRefusal::SameName));
        let hidden_same = ListLook {
            hidden: vec!["Stage".to_string()],
            labels: BTreeMap::from([("Owner".to_string(), "Stage".to_string())]),
            ..ListLook::default()
        };
        assert!(hidden_same.arrange(&columns).is_ok());
    }

    #[test]
    fn rooms_follow_what_each_column_holds() {
        let page = ListPage {
            columns: vec![
                ListColumn {
                    name: "id".to_string(),
                    label: "id".to_string(),
                    kind: ColumnKind::Number,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Customer".to_string(),
                    label: "Customer".to_string(),
                    kind: ColumnKind::Text,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Stage".to_string(),
                    label: "Stage".to_string(),
                    kind: ColumnKind::Text,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Last note".to_string(),
                    label: "Last note".to_string(),
                    kind: ColumnKind::Text,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Value".to_string(),
                    label: "Value".to_string(),
                    kind: ColumnKind::Number,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Signed".to_string(),
                    label: "Signed".to_string(),
                    kind: ColumnKind::Flag,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Due".to_string(),
                    label: "Due".to_string(),
                    kind: ColumnKind::Date,
                    sheet: None,
                    ..Default::default()
                },
                ListColumn {
                    name: "Seen".to_string(),
                    label: "Seen".to_string(),
                    kind: ColumnKind::Date,
                    sheet: None,
                    ..Default::default()
                },
            ],
            rows: vec![
                vec![
                    Some("1".to_string()),
                    Some("Crestline Roof".to_string()),
                    Some("Quote sent".to_string()),
                    Some("Wants gutters included, no Friday visits".to_string()),
                    Some("$6,500".to_string()),
                    Some("true".to_string()),
                    Some("Dec 20".to_string()),
                    Some("Dec 18, 9:12 am".to_string()),
                ],
                vec![
                    Some("2".to_string()),
                    Some("Harbor Plumbing".to_string()),
                    Some("New".to_string()),
                    None,
                    Some("$1,234,567,890.00".to_string()),
                    Some("false".to_string()),
                ],
            ],
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        };

        assert_eq!(page.name_column(), Some(1));
        assert_eq!(
            page.rooms(),
            vec![
                ColumnRoom::Fixed(8),
                ColumnRoom::Share(1.3),
                ColumnRoom::Fixed(10),
                ColumnRoom::Share(40.0 / 14.0),
                ColumnRoom::Fixed(16),
                ColumnRoom::Fixed(6),
                ColumnRoom::Fixed(8),
                ColumnRoom::Fixed(15),
            ]
        );
    }

    #[test]
    fn columns_leave_from_the_far_end_when_room_runs_out() {
        let rooms = [
            ColumnRoom::Share(1.3),
            ColumnRoom::Fixed(12),
            ColumnRoom::Share(32.0 / 14.0),
            ColumnRoom::Fixed(12),
            ColumnRoom::Fixed(6),
            ColumnRoom::Fixed(8),
        ];
        let always = [Some(0), Some(5)];
        let fit = |chars| columns_that_fit(&rooms, &always, chars);
        assert_eq!(fit(180), vec![true; 6]);
        assert_eq!(fit(102), vec![true; 6]);
        assert_eq!(fit(101), vec![true, true, true, true, false, true]);
        assert_eq!(fit(80), vec![true, true, true, false, false, true]);
        assert_eq!(fit(60), vec![true, true, false, false, false, true]);
        assert_eq!(fit(40), vec![true, false, false, false, false, true]);
        assert_eq!(fit(0), vec![true, false, false, false, false, true]);
    }

    #[test]
    fn appended_rows_keep_their_own_keys() {
        let columns = vec![ListColumn {
            name: "Customer".to_string(),
            label: "Customer".to_string(),
            kind: ColumnKind::Text,
            sheet: Some("customer".to_string()),
            ..Default::default()
        }];
        let row = |text: &str| vec![Some(text.to_string())];
        let mut page = ListPage {
            columns: columns.clone(),
            rows: vec![row("Crestline Roof")],
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        };

        assert!(page.append(ListPage {
            columns: columns.clone(),
            rows: vec![row("Harbor Plumbing")],
            keys: vec![row("7")],
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }));
        assert_eq!(page.rows.len(), 2);
        assert_eq!(page.opens(0, 0), None);
        assert_eq!(
            page.opens(1, 0),
            Some(SheetRef {
                kind: "customer".to_string(),
                key: "7".to_string(),
            })
        );

        let other = vec![ListColumn {
            name: "Job".to_string(),
            label: "Job".to_string(),
            kind: ColumnKind::Text,
            sheet: None,
            ..Default::default()
        }];
        assert!(!page.append(ListPage {
            columns: other,
            rows: vec![row("Storm check")],
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }));
        assert_eq!(page.rows.len(), 2);
    }

    #[test]
    fn appended_rows_keep_their_row_keys_in_step() {
        let columns = vec![ListColumn {
            name: "Customer".to_string(),
            label: "Customer".to_string(),
            kind: ColumnKind::Text,
            sheet: None,
            ..Default::default()
        }];
        let row = |text: &str| vec![Some(text.to_string())];
        let mut page = ListPage {
            columns: columns.clone(),
            rows: vec![row("Crestline Roof")],
            keys: Vec::new(),
            edit: None,
            row_keys: vec![serde_json::json!({"id": 1})],
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        };
        assert!(page.append(ListPage {
            columns: columns.clone(),
            rows: vec![row("Harbor Plumbing")],
            keys: Vec::new(),
            edit: None,
            row_keys: vec![serde_json::json!({"id": 2})],
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }));
        assert_eq!(page.row_keys.len(), 2);
        assert_eq!(page.row_keys[1], serde_json::json!({"id": 2}));
        let mut plain = ListPage {
            columns,
            rows: vec![row("A")],
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        };
        assert!(plain.append(ListPage {
            columns: vec![ListColumn {
                name: "Customer".to_string(),
                label: "Customer".to_string(),
                kind: ColumnKind::Text,
                sheet: None,
                ..Default::default()
            }],
            rows: vec![row("B")],
            keys: Vec::new(),
            edit: None,
            row_keys: Vec::new(),
            matching: None,
            look: Default::default(),
            views: Default::default(),
            whatsapp: None,
        }));
        assert!(plain.row_keys.is_empty());
    }

    #[test]
    fn views_are_read_leniently() {
        let parsed = |json: &str| {
            let value: Json = serde_json::from_str(json).unwrap();
            ListViews::read(Some(&value))
        };
        let views = parsed(
            r#"{"board":{"by":"Stage","name":"Job","detail":"Customer","amount":"Price"},
                "calendar":{"day":"Starts","name":"Job"},
                "timeline":{"by":"Starts"}}"#,
        );
        assert_eq!(
            views.board,
            Some(BoardView {
                by: "Stage".to_string(),
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
                amount: Some("Price".to_string()),
            })
        );
        assert_eq!(
            views.calendar,
            Some(CalendarView {
                day: "Starts".to_string(),
                end: None,
                name: Some("Job".to_string()),
                detail: None,
            })
        );

        let missing = parsed(r#"{"board":{"name":"Job"},"calendar":{"day":7},"other":{}}"#);
        assert_eq!(missing, ListViews::default());
        assert_eq!(
            ListViews::read(Some(&serde_json::json!("none"))),
            ListViews::default()
        );
    }

    #[test]
    fn a_view_that_names_a_missing_column_is_left_out() {
        let columns: Vec<(String, bool)> = [
            ("Job", false),
            ("Customer", false),
            ("Owner", false),
            ("Starts", true),
            ("Price", false),
        ]
        .into_iter()
        .map(|(name, day)| (name.to_string(), day))
        .collect();
        let views = ListViews {
            board: Some(BoardView {
                by: "Owner".to_string(),
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
                amount: Some("Price".to_string()),
            }),
            calendar: Some(CalendarView {
                day: "Starts".to_string(),
                end: None,
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
            }),
            timeline: None,
        };
        assert_eq!(views.on_columns(&columns), views);
        for missing in ["by", "name", "detail", "amount"] {
            let mut board = views.board.clone().unwrap();
            match missing {
                "by" => board.by = "Gone".to_string(),
                "name" => board.name = Some("Gone".to_string()),
                "detail" => board.detail = Some("Gone".to_string()),
                _ => board.amount = Some("Gone".to_string()),
            }
            let kept = ListViews {
                board: Some(board),
                calendar: views.calendar.clone(),
                timeline: None,
            }
            .on_columns(&columns);
            assert_eq!(kept.board, None);
            assert_eq!(kept.calendar, views.calendar);
        }
        let wrong_day = ListViews {
            board: views.board.clone(),
            calendar: Some(CalendarView {
                day: "Job".to_string(),
                end: None,
                name: Some("Gone".to_string()),
                detail: None,
            }),
            timeline: None,
        };
        assert_eq!(wrong_day.on_columns(&columns).calendar, None);
        let wrong_detail = ListViews {
            board: views.board.clone(),
            calendar: Some(CalendarView {
                day: "Starts".to_string(),
                end: None,
                name: Some("Job".to_string()),
                detail: Some("Gone".to_string()),
            }),
            timeline: None,
        };
        let kept = wrong_detail.on_columns(&columns);
        assert_eq!(kept.calendar, None);
        assert_eq!(kept.board, views.board);
    }

    #[test]
    fn a_timeline_and_calendar_end_are_read_leniently() {
        let value: Json = serde_json::from_str(
            r#"{"timeline":{"start":"Starts","end":"Ends","name":"Job","detail":"Customer",
                           "after":"after_job_id"},
                "calendar":{"day":"Starts","end":"Ends","name":"Job","detail":"Customer"}}"#,
        )
        .unwrap();
        let views = ListViews::read(Some(&value));
        assert_eq!(
            views.timeline,
            Some(TimelineView {
                start: "Starts".to_string(),
                end: Some("Ends".to_string()),
                name: Some("Job".to_string()),
                detail: Some("Customer".to_string()),
                after: Some("after_job_id".to_string()),
            })
        );
        assert_eq!(
            views
                .calendar
                .as_ref()
                .and_then(|calendar| calendar.end.as_deref()),
            Some("Ends")
        );
        let columns: Vec<(String, bool)> = [
            ("Job", false),
            ("Customer", false),
            ("Starts", true),
            ("Ends", true),
            ("after_job_id", false),
        ]
        .into_iter()
        .map(|(name, day)| (name.to_string(), day))
        .collect();
        assert_eq!(views.on_columns(&columns), views);

        let bad_start = ListViews {
            timeline: Some(TimelineView {
                start: "Job".to_string(),
                ..views.timeline.clone().unwrap()
            }),
            ..views.clone()
        };
        assert_eq!(bad_start.on_columns(&columns).timeline, None);

        let bad_end = ListViews {
            timeline: Some(TimelineView {
                end: Some("Job".to_string()),
                after: Some("Gone".to_string()),
                ..views.timeline.clone().unwrap()
            }),
            calendar: Some(CalendarView {
                end: Some("Job".to_string()),
                ..views.calendar.clone().unwrap()
            }),
            ..views.clone()
        };
        let kept = bad_end.on_columns(&columns);
        let timeline = kept.timeline.unwrap();
        assert_eq!(timeline.end, None);
        assert_eq!(timeline.after, None);
        assert_eq!(kept.calendar.unwrap().end, None);

        let bad_shape = ListViews::read(Some(&serde_json::json!({
            "timeline": {"start": 7, "end": "Ends"},
            "calendar": {"day": "Starts", "end": 7}
        })));
        assert_eq!(bad_shape.timeline, None);
        assert!(bad_shape.calendar.is_some());
        assert_eq!(bad_shape.calendar.unwrap().end, None);
    }

    #[test]
    fn a_look_keeps_a_view_the_list_has() {
        let views = ListViews {
            board: Some(BoardView {
                by: "Stage".to_string(),
                name: None,
                detail: None,
                amount: None,
            }),
            calendar: None,
            timeline: None,
        };
        let old: Json = serde_json::json!({"order": ["Job"]});
        assert_eq!(ListLook::from_json(Some(&old)).view, ListViewKind::List);
        let chosen: Json = serde_json::json!({"view": "calendar"});
        let chosen = ListLook::from_json(Some(&chosen));
        assert_eq!(chosen.view, ListViewKind::Calendar);
        assert!(!chosen.is_empty());
        assert_eq!(chosen.clean_views(&views), ListLook::default());
        let board = ListLook {
            view: ListViewKind::Board,
            ..Default::default()
        };
        assert!(!board.is_empty());
        assert_eq!(board.clean_views(&views), board);
        let unknown: Json = serde_json::json!({"view": "gantt"});
        assert_eq!(ListLook::from_json(Some(&unknown)).view, ListViewKind::List);
        let timeline: Json = serde_json::json!({"view": "timeline"});
        assert_eq!(
            ListLook::from_json(Some(&timeline)).view,
            ListViewKind::Timeline
        );
        let timeline_look = ListLook {
            view: ListViewKind::Timeline,
            ..Default::default()
        };
        assert_eq!(timeline_look.clean_views(&views), ListLook::default());
    }
}
