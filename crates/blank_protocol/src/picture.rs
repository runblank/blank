//! What the server and the app say to ask for a picture of a screen and answer it.

use blank_core::{
    BoardPage, CalendarPage, History, ListPage, ListSummary, ListViewKind, Page, PageSummary,
    Sheet, TimelinePage, TodayItem,
};
use serde::{Deserialize, Serialize};

/// Which screen a picture shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "screen", rename_all = "snake_case")]
pub enum LookAt {
    /// What Today shows.
    Today,
    /// One list, by its id. `form` opens its new-row form under the rows. `view` shows
    /// it as its board, its calendar or its timeline, with the calendar or timeline on
    /// `month` when given. `week` shows the calendar's week holding that day.
    List {
        list: String,
        #[serde(default, skip_serializing_if = "is_false")]
        form: bool,
        #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
        view: Option<ListViewKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        month: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        week: Option<String>,
    },
    /// One sheet, by its kind and key.
    Sheet { kind: String, key: String },
    /// One page, by its id.
    Page { page: String },
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// The size of a picture in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookSize {
    pub width: u32,
    pub height: u32,
}

/// What the sidebar and the day show around a screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookWorkspace {
    /// The workspace's lists, lowest `order` first.
    #[serde(default)]
    pub lists: Vec<ListSummary>,
    /// The workspace's pages, lowest `order` first.
    #[serde(default)]
    pub pages: Vec<PageSummary>,
    /// The day as Today's title says it. `None` when it could not be read.
    #[serde(default)]
    pub day: Option<String>,
    /// The day as `YYYY-MM-DD`, for calendars and the new-row form.
    #[serde(default)]
    pub date: Option<String>,
}

/// What the screen itself holds, as the views take it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "view", rename_all = "snake_case")]
pub enum LookView {
    Today {
        items: Vec<TodayItem>,
    },
    List {
        summary: ListSummary,
        page: ListPage,
        /// The list's board rows, when the look asked for its board.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        board: Option<Box<BoardPage>>,
        /// The list's calendar rows, when the look asked for its calendar.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calendar: Option<Box<CalendarPage>>,
        /// The list's timeline rows, when the look asked for its timeline.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<Box<TimelinePage>>,
    },
    Sheet {
        sheet: Sheet,
        /// The record's history when it has been read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history: Option<History>,
    },
    Page {
        page: Page,
    },
}

/// Everything a window needs to draw one screen: what surrounds it and what it holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookContent {
    pub workspace: LookWorkspace,
    pub view: LookView,
}

/// A picture the server asks a window to draw.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PictureAsked {
    /// The number the server knows this request by.
    pub id: u64,
    /// Which screen to draw.
    pub screen: LookAt,
    /// What the screen holds.
    pub content: LookContent,
    /// The size to draw at in points. `None` asks for the person's own window size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<LookSize>,
}

/// What a window drew, or why it drew nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureAnswer {
    /// The number the picture was asked with.
    pub id: u64,
    /// The picture as a PNG, base64 encoded. `None` when there is no picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
    /// Why there is no picture, in one plain sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The size the picture was drawn at in points, when one was drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<LookSize>,
}
