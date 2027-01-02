//! A list's switch between its rows and its board, and the board itself.

use std::collections::HashMap;

use blank_core::{
    Block, BoardCard, BoardColumn, BoardPage, CalendarItem, CalendarItemRow, CalendarPage, Filter,
    Json, JsonMap, ListViewKind, ListViews,
};
use blank_theme::ActiveTheme;
use blank_ui::{
    Mark, MarkKind, PickChoice, Segmented, SegmentedEvent, TextStyles, ToastTone, icons, sizes,
};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, Pixels, Point,
    SharedString, StyleRefinement, Subscription, Window, div, prelude::*, px,
};

use crate::actions::OpenRow;
use crate::board_view::{BoardEvent, BoardView};
use crate::calendar_view::{self, CalendarDay, CalendarEvent, CalendarView};
use crate::week_view::{WeekEvent, WeekItem, WeekView};

use super::{ChangeOutcome, ListEvent, ListNotice, ListView, PAGE_EDGE, ROW_EDGE};

#[path = "list_calendar.rs"]
mod list_calendar;

/// How a board, calendar or week takes the room its parent gives it.
fn view_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

/// How narrow a window is before the switch shows only its icons.
const NARROW_VIEW_WIDTH: f32 = 1000.0;
/// The column's value that marks a card with no value; see `board_block`.
const NOT_SET_VALUE: &str = "\u{0}";
/// What the column for cards with no value is called.
const NOT_SET_NAME: &str = "Not set";

/// What the board's columns are read under: a tab, search words and filters.
#[derive(Clone, PartialEq, Eq)]
struct BoardQueryKey {
    scope: Option<String>,
    search: Option<String>,
    filters: Vec<Filter>,
}

/// The board view showing a list's board, and the subscription to what it tells the list.
struct BoardEntry {
    view: Entity<BoardView>,
    _events: Subscription,
}

/// The calendar view showing a list's calendar, the watch on the month it shows and the
/// subscription to what it tells the list.
struct CalendarEntry {
    view: Entity<CalendarView>,
    _events: Subscription,
    _months: Subscription,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CalendarMode {
    #[default]
    Month,
    Week,
}

/// What a list keeps for its switch and its board.
#[derive(Default)]
pub(super) struct ListViewState {
    /// The switch between the list and its board, once the list has a board.
    switch: Option<Entity<Segmented>>,
    /// Keeps the switch's picked events connected.
    switch_events: Option<Subscription>,
    /// The view the person just clicked, shown until the saved page arrives.
    view_override: Option<ListViewKind>,
    /// Counts view clicks so late answers for older clicks are ignored.
    view_saves: u64,
    /// The rows of the list's board, when it declares one.
    board: Option<BoardPage>,
    /// The board view, once it has been drawn.
    board_view: Option<BoardEntry>,
    /// The board's columns of cards, as the board view was last given them.
    board_block: Option<Block>,
    /// Why the board's rows could not be read, when they could not.
    board_problem: Option<String>,
    /// The tab, search and filters the board's columns were read under.
    board_query: Option<BoardQueryKey>,
    /// How many cards from the start of each column to keep showing.
    board_shown: HashMap<Option<String>, u32>,
    /// Row keys to keep among their column's cards even when beyond its first.
    board_include: Vec<Json>,
    /// Counts board reads so late answers for older reads are ignored.
    board_reads: u64,
    /// The columns whose next cards are being read.
    board_more_loading: Vec<Option<String>>,
    /// The rows of the list's calendar, when it declares one.
    calendar: Option<CalendarPage>,
    /// The calendar view, once it has been drawn.
    calendar_view: Option<CalendarEntry>,
    /// The calendar's items as the calendar view was last given them.
    calendar_block: Option<Block>,
    /// Why the calendar's rows could not be read, when they could not.
    calendar_problem: Option<String>,
    /// Counts calendar reads so late answers for older reads are ignored.
    calendar_reads: u64,
    /// The span of days the calendar was last asked for.
    calendar_span: Option<(String, String)>,
    /// The tab, search and filters the calendar was last read under.
    calendar_query: Option<BoardQueryKey>,
    /// How many items of each day to keep showing.
    calendar_shown: HashMap<String, u32>,
    /// Row keys to keep among their day's items after a move.
    calendar_include: Vec<Json>,
    /// The day whose next items are being read.
    calendar_more_loading: Option<String>,
    /// What a list keeps for its timeline.
    pub(super) timeline: super::list_timeline::TimelineState,
    week_view: Option<Entity<WeekView>>,
    week_changes: Option<Subscription>,
    week_events: Option<Subscription>,
    calendar_mode: CalendarMode,
    calendar_switch: Option<Entity<Segmented>>,
    calendar_switch_events: Option<Subscription>,
    /// Today's day for pictures, when the window has no store.
    scene_today: Option<String>,
}

impl ListViewState {
    /// Forgets the view shown while another list is opened.
    pub(super) fn clear(&mut self) {
        self.view_override = None;
        self.view_saves = self.view_saves.wrapping_add(1);
        self.board = None;
        self.board_view = None;
        self.board_block = None;
        self.board_problem = None;
        self.board_query = None;
        self.board_shown.clear();
        self.board_include.clear();
        self.board_more_loading.clear();
        self.board_reads = self.board_reads.wrapping_add(1);
        self.calendar = None;
        self.calendar_view = None;
        self.calendar_block = None;
        self.calendar_problem = None;
        self.calendar_reads = self.calendar_reads.wrapping_add(1);
        self.calendar_span = None;
        self.calendar_query = None;
        self.calendar_shown.clear();
        self.calendar_include.clear();
        self.calendar_more_loading = None;
        self.timeline.clear();
        self.week_view = None;
        self.week_changes = None;
        self.week_events = None;
        self.calendar_mode = CalendarMode::Month;
        self.calendar_switch = None;
        self.calendar_switch_events = None;
    }
}

/// One choice in a list's view switch.
struct ViewChoice {
    view: ListViewKind,
    key: &'static str,
    label: &'static str,
    icon: &'static [u8],
}

/// The choices a list's switch offers. A new view is one line here.
const VIEW_CHOICES: &[ViewChoice] = &[
    ViewChoice {
        view: ListViewKind::List,
        key: "list",
        label: "List",
        icon: icons::LIST,
    },
    ViewChoice {
        view: ListViewKind::Board,
        key: "board",
        label: "Board",
        icon: icons::KANBAN,
    },
    ViewChoice {
        view: ListViewKind::Calendar,
        key: "calendar",
        label: "Calendar",
        icon: icons::CALENDAR,
    },
    ViewChoice {
        view: ListViewKind::Timeline,
        key: "timeline",
        label: "Timeline",
        icon: icons::CHART_GANTT,
    },
];

/// The choices the switch offers for a list with these views.
fn view_choices(views: &ListViews) -> Vec<PickChoice> {
    VIEW_CHOICES
        .iter()
        .filter(|choice| views.has(choice.view))
        .map(|choice| PickChoice::new(choice.key, choice.label))
        .collect()
}

/// The view a switch choice's key names.
fn view_of_key(key: &str) -> ListViewKind {
    VIEW_CHOICES
        .iter()
        .find(|choice| choice.key == key)
        .map_or(ListViewKind::List, |choice| choice.view)
}

/// The key of a view the switch can show, or `None` when it does not offer it.
fn key_of_view(view: ListViewKind) -> Option<&'static str> {
    VIEW_CHOICES
        .iter()
        .find(|choice| choice.view == view)
        .map(|choice| choice.key)
}

impl ListView {
    /// Whether the list declares a board, a calendar or a timeline.
    fn has_views(&self) -> bool {
        self.page.as_ref().is_some_and(|page| {
            page.views.board.is_some()
                || page.views.calendar.is_some()
                || page.views.timeline.is_some()
        })
    }

    /// The view shown: the one clicked or saved, with any view not drawn treated as list.
    fn shown_view(&self) -> ListViewKind {
        let Some(page) = self.page.as_ref() else {
            return ListViewKind::List;
        };
        match self.views.view_override.unwrap_or(page.look.view) {
            ListViewKind::List => ListViewKind::List,
            ListViewKind::Board if page.views.board.is_some() => ListViewKind::Board,
            ListViewKind::Calendar if page.views.calendar.is_some() => ListViewKind::Calendar,
            ListViewKind::Timeline if page.views.timeline.is_some() => ListViewKind::Timeline,
            _ => ListViewKind::List,
        }
    }

    /// Whether the list is showing its board in place of its rows.
    pub fn shows_board(&self) -> bool {
        self.shown_view() == ListViewKind::Board
    }

    /// Whether the list is showing its calendar in place of its rows.
    pub fn shows_calendar(&self) -> bool {
        self.shown_view() == ListViewKind::Calendar
    }

    /// Whether the list is showing its timeline in place of its rows.
    pub fn shows_timeline(&self) -> bool {
        self.shown_view() == ListViewKind::Timeline
    }

    /// The view the page read last has saved for this list.
    pub fn saved_view(&self) -> Option<ListViewKind> {
        self.page.as_ref().map(|page| page.look.view)
    }

    /// The focus handle of the board view, when the board has been made.
    pub fn board_focus_handle(&self, cx: &App) -> Option<FocusHandle> {
        self.views
            .board_view
            .as_ref()
            .map(|entry| entry.view.read(cx).focus_handle(cx))
    }

    /// Where to press on the first card of the board's column `from` and let go on the
    /// column `to`, for the walk-through's drag.
    pub fn board_drag_points_for_scene(
        &self,
        from: usize,
        to: usize,
        cx: &App,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        self.views
            .board_view
            .as_ref()
            .and_then(|entry| entry.view.read(cx).drag_points_for_scene(from, to))
    }

    /// Whether the board is by the column the list's tabs are made from. That column is
    /// not among the shown columns, while a column the person hid is named in their look.
    pub(crate) fn board_by_scope(&self) -> bool {
        let Some(page) = self.page.as_ref() else {
            return false;
        };
        let Some(board) = page.views.board.as_ref() else {
            return false;
        };
        !page.columns.iter().any(|column| column.name == board.by)
            && !page.look.hidden.iter().any(|name| name == &board.by)
    }

    /// A page has arrived: once it carries the clicked view, the override is done.
    pub(super) fn sync_views_after_show(&mut self) {
        self.views.board_problem = None;
        self.views.calendar_problem = None;
        let query = self.current_choices().query();
        let query = BoardQueryKey {
            scope: self.scope.clone(),
            search: query.search,
            filters: query.filters,
        };
        if self.views.board_query.as_ref() != Some(&query) {
            self.views.board_query = Some(query.clone());
            self.views.board_shown.clear();
            self.views.board_include.clear();
            self.views.board_more_loading.clear();
            self.views.board_reads = self.views.board_reads.wrapping_add(1);
        }
        if self.views.calendar_query.as_ref() != Some(&query) {
            self.views.calendar_query = Some(query);
            self.views.calendar_shown.clear();
            self.views.calendar_include.clear();
            self.views.calendar_more_loading = None;
            self.views.calendar_reads = self.views.calendar_reads.wrapping_add(1);
        }
        let Some(target) = self.views.view_override else {
            return;
        };
        let Some(page) = self.page.as_ref() else {
            self.views.view_override = None;
            return;
        };
        let drawable = match target {
            ListViewKind::List => true,
            ListViewKind::Board => page.views.board.is_some(),
            ListViewKind::Calendar => page.views.calendar.is_some(),
            ListViewKind::Timeline => page.views.timeline.is_some(),
        };
        if page.look.view == target || !drawable {
            self.views.view_override = None;
        }
    }

    /// The rows of the list's board that were read last, when the list declares a board.
    pub fn board_page(&self) -> Option<&BoardPage> {
        self.views.board.as_ref()
    }

    /// How many cards from the start of each column the board keeps showing.
    pub fn board_showing(&self) -> Vec<(Option<String>, u32)> {
        self.views
            .board_shown
            .iter()
            .map(|(column, count)| (column.clone(), *count))
            .collect()
    }

    /// Scrolls one column of the board down to a card, for a picture.
    pub fn scroll_board_column_for_scene(
        &mut self,
        column_index: usize,
        card_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.views.board_view.as_ref() {
            entry.view.update(cx, |view, cx| {
                view.scroll_column_for_scene(column_index, card_index, cx)
            });
        }
        cx.notify();
    }

    /// Row keys the board keeps among their column's cards even when beyond its first.
    pub fn board_include(&self) -> Vec<Json> {
        self.views.board_include.clone()
    }

    /// Shows `view` in a picture without saving it as the list's chosen view.
    pub(crate) fn show_view_for_picture(&mut self, view: ListViewKind, cx: &mut Context<Self>) {
        self.views.view_override = Some(view);
        cx.notify();
    }

    /// Opens `day` under the grid and scrolls to its end, for a picture.
    pub fn open_calendar_day_for_picture(
        &mut self,
        day: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.ensure_calendar_view(window, cx);
        view.update(cx, |view, cx| {
            view.open_day_for_scene(day, window, cx);
            view.scroll_to_end_for_scene(cx);
        });
        cx.notify();
    }

    /// Turns the calendar to `month`, written `YYYY-MM`, for a picture.
    pub(crate) fn show_calendar_month_for_picture(
        &mut self,
        month: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.ensure_calendar_view(window, cx);
        view.update(cx, |view, cx| view.show_month(month, cx));
        cx.notify();
    }

    /// Shows the week of `day`, written `YYYY-MM-DD`, for a picture.
    pub fn show_calendar_week_for_picture(
        &mut self,
        day: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_calendar_mode(CalendarMode::Week, window, cx);
        let view = self.ensure_week_view(window, cx);
        view.update(cx, |view, cx| view.show_week(day, cx));
        cx.notify();
    }

    /// Scrolls the week's hours to its first timed item, for a picture.
    pub(crate) fn scroll_calendar_week_first_item_for_picture(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.views.week_view.clone() {
            view.update(cx, |view, cx| view.scroll_to_first_item_for_picture(cx));
        }
    }

    /// Fixes the week's now line to minutes after midnight, for a picture.
    pub fn set_calendar_now_for_picture(&mut self, minute: u16, cx: &mut Context<Self>) {
        if let Some(view) = self.views.week_view.clone() {
            view.update(cx, |view, cx| view.set_now(minute, cx));
        }
    }

    /// Shows the board rows read for this list.
    pub fn show_board(&mut self, board: BoardPage, cx: &mut Context<Self>) {
        let block = board_block(&board);
        let counts = board.columns.iter().map(|column| column.count).collect();
        for column in &board.columns {
            self.views
                .board_shown
                .entry(column.value.clone())
                .or_insert(blank_core::BOARD_CARDS);
        }
        self.views.board_more_loading.clear();
        self.views.board_reads = self.views.board_reads.wrapping_add(1);
        self.views.board = Some(board);
        self.views.board_block = Some(block.clone());
        self.views.board_problem = None;
        let view = self.ensure_board_view(cx);
        view.update(cx, |view, cx| view.show_counted(block, counts, cx));
        cx.notify();
    }

    /// Says why the board's rows could not be read, without dropping the list's rows.
    pub fn fail_board(&mut self, reason: impl Into<String>, cx: &mut Context<Self>) {
        self.views.board_problem = Some(reason.into());
        self.views.board = None;
        self.views.board_block = None;
        cx.notify();
    }

    /// The calendar rows that were read last, when the list declares a calendar.
    pub fn calendar_page(&self) -> Option<&CalendarPage> {
        self.views.calendar.as_ref()
    }

    /// Today's day as `YYYY-MM-DD`, for pictures in a window without a store.
    pub fn set_today_for_scene(&mut self, day: &str) {
        self.views.scene_today = Some(day.to_string());
    }

    /// Today's day as `YYYY-MM-DD` from the store, or the day set for pictures.
    pub(super) fn calendar_today(&self, cx: &App) -> Option<String> {
        self.store
            .as_ref()
            .and_then(|store| store.read(cx).date().map(str::to_string))
            .or_else(|| self.views.scene_today.clone())
    }

    /// Whether the list's calendar declares an end column.
    fn calendar_end_declared(&self) -> bool {
        self.page
            .as_ref()
            .and_then(|page| page.views.calendar.as_ref())
            .is_some_and(|calendar| calendar.end.is_some())
    }

    /// The first and last days the shown calendar part covers, as `YYYY-MM-DD`.
    pub fn calendar_span(&self, cx: &App) -> Option<(String, String)> {
        if self.views.calendar_mode == CalendarMode::Week {
            if let Some(view) = self.views.week_view.as_ref() {
                return Some(view.read(cx).shown_span());
            }
            let today = self.calendar_today(cx)?;
            return list_calendar::week_span(&today);
        }
        if let Some(entry) = self.views.calendar_view.as_ref() {
            return Some(entry.view.read(cx).shown_span());
        }
        let today = self.calendar_today(cx)?;
        calendar_view::month_span(&today)
    }

    /// Where a day's cell was drawn in the list's month, for the walk-through.
    pub fn calendar_month_day_bounds_for_scene(
        &self,
        day: &str,
        cx: &App,
    ) -> Option<Bounds<Pixels>> {
        self.views
            .calendar_view
            .as_ref()?
            .view
            .read(cx)
            .day_bounds_for_scene(day)
    }

    /// Where item `row` was drawn on `day` in the list's month, for the walk-through.
    pub fn calendar_month_item_bounds_for_scene(
        &self,
        row: &Json,
        day: &str,
        cx: &App,
    ) -> Option<Bounds<Pixels>> {
        self.views
            .calendar_view
            .as_ref()?
            .view
            .read(cx)
            .item_bounds_for_scene(row, day)
    }

    /// Where the list month's previous button was drawn, for the walk-through.
    pub fn calendar_month_previous_bounds_for_scene(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.views
            .calendar_view
            .as_ref()?
            .view
            .read(cx)
            .previous_button_bounds_for_scene()
    }

    /// Where the list month's next button was drawn, for the walk-through.
    pub fn calendar_month_next_bounds_for_scene(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.views
            .calendar_view
            .as_ref()?
            .view
            .read(cx)
            .next_button_bounds_for_scene()
    }

    /// Where item `row` was drawn in the list's week, for the walk-through.
    pub fn calendar_week_item_bounds_for_scene(
        &self,
        row: &Json,
        cx: &App,
    ) -> Option<Bounds<Pixels>> {
        self.views
            .week_view
            .as_ref()?
            .read(cx)
            .item_bounds_for_scene(row)
    }

    /// Where the half hour starting at `minute` of `day` was drawn in the list's week, for
    /// the walk-through.
    pub fn calendar_week_time_bounds_for_scene(
        &self,
        day: &str,
        minute: u16,
        cx: &App,
    ) -> Option<Bounds<Pixels>> {
        self.views
            .week_view
            .as_ref()?
            .read(cx)
            .time_bounds_for_scene(day, minute)
    }

    /// The middle of `day`'s cell in the list week's all-day line, for the walk-through.
    pub fn calendar_week_all_day_point_for_scene(
        &self,
        day: &str,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        self.views
            .week_view
            .as_ref()?
            .read(cx)
            .all_day_point_for_scene(day)
    }

    /// Where the list week's previous button was drawn, for the walk-through.
    pub fn calendar_week_previous_bounds_for_scene(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.views
            .week_view
            .as_ref()?
            .read(cx)
            .previous_button_bounds_for_scene()
    }

    /// Where the list week's next button was drawn, for the walk-through.
    pub fn calendar_week_next_bounds_for_scene(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.views
            .week_view
            .as_ref()?
            .read(cx)
            .next_button_bounds_for_scene()
    }

    /// Where a choice of the shown calendar's Month or Week switch was drawn, for the
    /// walk-through.
    pub fn calendar_switch_choice_point_for_scene(
        &self,
        key: &str,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        if self.views.calendar_mode == CalendarMode::Week {
            self.views
                .week_view
                .as_ref()?
                .read(cx)
                .switch_choice_point_for_scene(key)
        } else {
            self.views
                .calendar_view
                .as_ref()?
                .view
                .read(cx)
                .switch_choice_point_for_scene(key)
        }
    }

    /// Shows the calendar rows read for this list.
    pub fn show_calendar(&mut self, mut calendar: CalendarPage, cx: &mut Context<Self>) {
        for day in &mut calendar.days {
            calendar_view::order_items_by_time(&mut day.items);
        }
        let block = calendar_block(&calendar, &self.views.calendar_include);
        let add = calendar.add.is_some();
        let moving = list_calendar::can_move(&calendar, self.calendar_end_declared());
        let stretch = list_calendar::can_stretch(&calendar);
        if self.views.calendar_mode == CalendarMode::Week {
            if let Some(view) = self.views.week_view.clone() {
                let items = week_items(&calendar);
                let more = week_day_more(&calendar);
                view.update(cx, |view, cx| {
                    view.set_items(items, cx);
                    view.set_day_more(more, cx);
                    view.set_add_enabled(add, cx);
                    view.set_move_enabled(moving, cx);
                    view.set_stretch_enabled(stretch, cx);
                });
            }
        } else if let Some(entry) = self.views.calendar_view.as_ref() {
            let days = calendar_days(&calendar);
            let loading = self.views.calendar_more_loading.clone();
            entry.view.update(cx, |view, cx| {
                view.set_block(&block, cx);
                view.set_days(&days, cx);
                view.set_more_loading(loading.as_deref(), cx);
                view.set_add_enabled(add, cx);
                view.set_move_enabled(moving, cx);
            });
        }
        self.views.calendar = Some(calendar);
        self.views.calendar_block = Some(block);
        self.views.calendar_problem = None;
        cx.notify();
    }

    /// Says why the calendar's rows could not be read, without dropping the list's rows.
    pub fn fail_calendar(&mut self, reason: impl Into<String>, cx: &mut Context<Self>) {
        self.views.calendar_problem = Some(reason.into());
        self.views.calendar = None;
        self.views.calendar_block = None;
        if self.views.calendar_mode == CalendarMode::Week {
            if let Some(view) = self.views.week_view.as_ref() {
                view.update(cx, |view, cx| {
                    view.set_items(Vec::new(), cx);
                    view.set_day_more(HashMap::new(), cx);
                });
            }
        } else if let Some(entry) = self.views.calendar_view.as_ref() {
            entry.view.update(cx, |view, cx| {
                view.set_block(&empty_calendar_block(), cx);
                view.clear_days(cx);
            });
        }
        cx.notify();
    }

    /// Reads the month or week the calendar turned to, when it changed.
    fn calendar_span_changed(&mut self, cx: &mut Context<Self>) {
        let Some(span) = self.calendar_span(cx) else {
            return;
        };
        if self.views.calendar_span.as_ref() != Some(&span) {
            self.views.calendar_shown.clear();
            self.views.calendar_include.clear();
            self.views.calendar_more_loading = None;
            self.reload_calendar(cx);
        } else {
            self.calendar_opened_changed(cx);
        }
    }

    /// Reads an opened day's first 50 items when the month holds only its first ones.
    fn calendar_opened_changed(&mut self, cx: &mut Context<Self>) {
        if self.views.calendar_mode != CalendarMode::Month {
            return;
        }
        let Some(day) = self
            .views
            .calendar_view
            .as_ref()
            .and_then(|entry| entry.view.read(cx).opened_day())
        else {
            return;
        };
        if self.views.calendar_more_loading.is_some() {
            return;
        }
        let (count, shown) = self
            .views
            .calendar
            .as_ref()
            .and_then(|calendar| calendar.days.iter().find(|page| page.day == day))
            .map(|page| (page.count, page.items.len() as u64))
            .unwrap_or((0, 0));
        let wanted = self
            .views
            .calendar_shown
            .get(&day)
            .copied()
            .unwrap_or(blank_core::CALENDAR_MORE_ITEMS)
            .max(blank_core::CALENDAR_MORE_ITEMS);
        self.views.calendar_shown.insert(day.clone(), wanted);
        if count > shown && u64::from(wanted) > shown {
            self.calendar_more(&day, wanted, cx);
        }
    }

    /// Reads more of a list calendar day's items, up to `want` items in all.
    fn calendar_more(&mut self, day: &str, want: u32, cx: &mut Context<Self>) {
        if self.views.calendar_more_loading.is_some() {
            return;
        }
        let Some(page) = self
            .views
            .calendar
            .as_ref()
            .and_then(|calendar| calendar.days.iter().find(|page| page.day == day))
        else {
            return;
        };
        let offset = page.items.len() as u32;
        if u64::from(offset) >= page.count || want <= offset {
            return;
        }
        let limit = u64::from(want - offset)
            .min(page.count - u64::from(offset))
            .min(u64::from(blank_core::CALENDAR_MORE_ITEMS)) as u32;
        if limit == 0 {
            return;
        }
        let (Some(store), Some(list)) = (self.store.clone(), self.list_id.clone()) else {
            return;
        };
        let query = self.current_choices().query();
        let attempt = self.views.calendar_reads;
        let asked = store.read(cx).calendar_more(
            &list,
            self.scope.as_deref(),
            query.search.as_deref(),
            query.filters,
            day,
            offset,
            limit,
            cx,
        );
        let Some(asked) = asked else {
            return;
        };
        self.views.calendar_more_loading = Some(day.to_string());
        if let Some(entry) = self.views.calendar_view.as_ref() {
            entry
                .view
                .update(cx, |view, cx| view.set_more_loading(Some(day), cx));
        }
        cx.notify();
        let day = day.to_string();
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                this.calendar_more_finished(&list, attempt, &day, answer, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Adds a day's next items under the ones shown.
    fn calendar_more_finished(
        &mut self,
        list: &str,
        attempt: u64,
        day: &str,
        answer: anyhow::Result<CalendarPage>,
        cx: &mut Context<Self>,
    ) {
        if self.list_id.as_deref() != Some(list) {
            return;
        }
        if self.views.calendar_reads != attempt {
            if self.views.calendar_more_loading.as_deref() == Some(day) {
                self.views.calendar_more_loading = None;
                if let Some(entry) = self.views.calendar_view.as_ref() {
                    entry
                        .view
                        .update(cx, |view, cx| view.set_more_loading(None, cx));
                }
                cx.notify();
            }
            return;
        }
        self.views.calendar_more_loading = None;
        let Ok(incoming) = answer else {
            self.cancel_calendar_more(cx);
            return;
        };
        let Some(next) = incoming.days.into_iter().next() else {
            self.cancel_calendar_more(cx);
            return;
        };
        let updated = if let Some(calendar) = self.views.calendar.as_mut()
            && let Some(page) = calendar.days.iter_mut().find(|page| page.day == day)
        {
            page.items.extend(next.items);
            page.count = next.count;
            let shown = page.items.len() as u32;
            self.views.calendar_shown.insert(day.to_string(), shown);
            Some(calendar.clone())
        } else {
            None
        };
        if let Some(calendar) = updated {
            self.show_calendar(calendar, cx);
        } else {
            self.cancel_calendar_more(cx);
        }
    }

    /// Stops dimming an opened day's Show more button after a read that gave nothing.
    fn cancel_calendar_more(&mut self, cx: &mut Context<Self>) {
        self.views.calendar_more_loading = None;
        if let Some(entry) = self.views.calendar_view.as_ref() {
            entry
                .view
                .update(cx, |view, cx| view.set_more_loading(None, cx));
        }
        cx.notify();
    }

    /// Shows the month with `day` opened, from a click on more of a day in the week.
    fn open_month_day(&mut self, day: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.views.calendar_mode = CalendarMode::Month;
        self.views.calendar_shown.clear();
        self.views.calendar_include.clear();
        self.views.calendar_more_loading = None;
        let view = self.ensure_calendar_view(window, cx);
        let month = day.get(..7).map(str::to_string);
        view.update(cx, |view, cx| {
            if let Some(month) = &month {
                view.show_month(month, cx);
            }
            view.open_day_for_scene(day, window, cx);
        });
        self.reload_calendar(cx);
        cx.notify();
    }

    /// Reads the list's calendar rows for the month it shows, when it declares a calendar.
    pub(super) fn reload_calendar(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        if page.views.calendar.is_none() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(list) = self.list_id.clone() else {
            return;
        };
        let Some((first, last)) = self.calendar_span(cx) else {
            return;
        };
        self.views.calendar_span = Some((first.clone(), last.clone()));
        if self.views.calendar_more_loading.take().is_some()
            && let Some(entry) = self.views.calendar_view.as_ref()
        {
            entry
                .view
                .update(cx, |view, cx| view.set_more_loading(None, cx));
        }
        let query = self.current_choices().query();
        let search = query.search;
        let filters = query.filters;
        let scope = self.scope.clone();
        let mut showing = Vec::new();
        if self.views.calendar_mode == CalendarMode::Week {
            for day in list_calendar::span_days(&first, &last) {
                showing.push(blank_protocol::CalendarDayShowing {
                    day,
                    count: blank_core::CALENDAR_MORE_ITEMS,
                });
            }
        } else if let Some(day) = self
            .views
            .calendar_view
            .as_ref()
            .and_then(|entry| entry.view.read(cx).opened_day())
        {
            let count = self
                .views
                .calendar_shown
                .get(&day)
                .copied()
                .unwrap_or(blank_core::CALENDAR_MORE_ITEMS)
                .max(blank_core::CALENDAR_MORE_ITEMS);
            self.views.calendar_shown.insert(day.clone(), count);
            showing.push(blank_protocol::CalendarDayShowing { day, count });
        }
        let include = self.views.calendar_include.clone();
        self.views.calendar_reads = self.views.calendar_reads.wrapping_add(1);
        let attempt = self.views.calendar_reads;
        let asked = store.read(cx).calendar_days(
            &list,
            scope.as_deref(),
            search.as_deref(),
            filters,
            showing,
            include,
            &first,
            &last,
            cx,
        );
        let Some(asked) = asked else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if this.views.calendar_reads != attempt
                    || this.list_id.as_deref() != Some(list.as_str())
                {
                    return;
                }
                match answer {
                    Ok(calendar) => this.show_calendar(calendar, cx),
                    Err(error) => this.fail_calendar(format!("{error:#}"), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// The calendar view, made the first time the calendar is shown.
    fn ensure_calendar_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<CalendarView> {
        if let Some(entry) = self.views.calendar_view.as_ref() {
            return entry.view.clone();
        }
        let block = self
            .views
            .calendar_block
            .clone()
            .unwrap_or_else(empty_calendar_block);
        let today = self.calendar_today(cx).unwrap_or_default();
        let add = self
            .views
            .calendar
            .as_ref()
            .is_some_and(|calendar| calendar.add.is_some());
        let end_declared = self.calendar_end_declared();
        let moving = self
            .views
            .calendar
            .as_ref()
            .is_some_and(|calendar| list_calendar::can_move(calendar, end_declared));
        let view = cx.new(|cx| {
            let mut view = CalendarView::new(&block, &today, cx);
            view.set_add_enabled(add, cx);
            view.set_move_enabled(moving, cx);
            view
        });
        if let Some(calendar) = self.views.calendar.as_ref() {
            let days = calendar_days(calendar);
            let loading = self.views.calendar_more_loading.clone();
            view.update(cx, |view, cx| {
                view.set_days(&days, cx);
                view.set_more_loading(loading.as_deref(), cx);
            });
        }
        let events = cx.subscribe_in(
            &view,
            window,
            |this: &mut ListView, _, event: &CalendarEvent, window, cx| {
                this.calendar_event(event, window, cx);
            },
        );
        let months = cx.observe(&view, |this: &mut ListView, _, cx| {
            this.calendar_span_changed(cx);
        });
        self.views.calendar_view = Some(CalendarEntry {
            view: view.clone(),
            _events: events,
            _months: months,
        });
        view
    }

    fn ensure_week_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<WeekView> {
        if let Some(view) = self.views.week_view.as_ref() {
            return view.clone();
        }
        let today = self.calendar_today(cx).unwrap_or_default();
        let items = self
            .views
            .calendar
            .as_ref()
            .map(week_items)
            .unwrap_or_default();
        let end_declared = self.calendar_end_declared();
        let calendar = self.views.calendar.as_ref();
        let add = calendar.is_some_and(|calendar| calendar.add.is_some());
        let moving =
            calendar.is_some_and(|calendar| list_calendar::can_move(calendar, end_declared));
        let stretch = calendar.is_some_and(list_calendar::can_stretch);
        let more = self
            .views
            .calendar
            .as_ref()
            .map(week_day_more)
            .unwrap_or_default();
        let view = cx.new(|cx| {
            let mut view = WeekView::new(&today, items, cx);
            view.set_day_more(more, cx);
            view.set_add_enabled(add, cx);
            view.set_move_enabled(moving, cx);
            view.set_stretch_enabled(stretch, cx);
            view
        });
        let events = cx.subscribe_in(
            &view,
            window,
            |this: &mut ListView, _, event: &WeekEvent, window, cx| {
                this.week_event(event, window, cx);
            },
        );
        let changes = cx.observe(&view, |this: &mut ListView, _, cx| {
            this.calendar_span_changed(cx);
        });
        self.views.week_view = Some(view.clone());
        self.views.week_events = Some(events);
        self.views.week_changes = Some(changes);
        view
    }

    /// Takes what the week tells the list.
    fn week_event(&mut self, event: &WeekEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            WeekEvent::Opened(at) => cx.emit(ListEvent::Opened(at.clone())),
            WeekEvent::AddAt { day, minute } => {
                self.add_week_row(day, *minute, window, cx);
            }
            WeekEvent::Moved { row, day, minute } => {
                self.include_calendar_row(row);
                let change = self.views.calendar.as_ref().and_then(|calendar| {
                    let move_day = calendar.move_day.as_ref()?;
                    let item = calendar_row(calendar, row)?;
                    list_calendar::move_change(move_day, item, day, *minute)
                });
                if let Some(change) = change {
                    self.send_changes(vec![change], ChangeOutcome::MoveItem, cx);
                }
            }
            WeekEvent::Stretched {
                row,
                end_day,
                end_minute,
            } => {
                self.include_calendar_row(row);
                let change = self.views.calendar.as_ref().and_then(|calendar| {
                    let move_day = calendar.move_day.as_ref()?;
                    let item = calendar_row(calendar, row)?;
                    list_calendar::stretch_change(move_day, item, end_day, *end_minute)
                });
                if let Some(change) = change {
                    self.send_changes(vec![change], ChangeOutcome::MoveItem, cx);
                }
            }
            WeekEvent::Shown { .. } => {}
            WeekEvent::MoreOn { day } => self.open_month_day(day, window, cx),
        }
    }

    /// Puts the week's items back as the list last read them, after a refused change.
    pub(super) fn restore_week_items(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.views.week_view.clone() {
            let items = self
                .views
                .calendar
                .as_ref()
                .map(week_items)
                .unwrap_or_default();
            view.update(cx, |view, cx| view.set_items(items, cx));
        }
    }

    /// Keeps a moved item among its day's items even when beyond its first ones.
    fn include_calendar_row(&mut self, row: &Json) {
        if !self.views.calendar_include.contains(row) {
            self.views.calendar_include.push(row.clone());
        }
    }

    /// Opens the new-row form at `day` and `minute` from the list's week.
    fn add_week_row(
        &mut self,
        day: &str,
        minute: Option<u16>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(add) = self
            .views
            .calendar
            .as_ref()
            .and_then(|calendar| calendar.add.clone())
        else {
            return;
        };
        let mut values = Vec::new();
        let day_value = match minute {
            Some(minute) if add.time => format!("{day} {}", list_calendar::time_text(minute)),
            _ => day.to_string(),
        };
        values.push((add.field.clone(), day_value));
        if let Some(minute) = minute
            && let Some(end) = add.end.as_ref()
            && end.time
        {
            let total = u32::from(minute) + 60;
            let end_day = list_calendar::shift_day(day, i64::from(total / 1440))
                .unwrap_or_else(|| day.to_string());
            let end_minute = (total % 1440) as u16;
            values.push((
                end.field.clone(),
                format!("{end_day} {}", list_calendar::time_text(end_minute)),
            ));
        }
        let refs: Vec<(&str, &str)> = values
            .iter()
            .map(|(field, value)| (field.as_str(), value.as_str()))
            .collect();
        self.open_new_row_with_values(&refs, window, cx);
    }

    fn calendar_heading_switch(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Segmented> {
        let switch = if let Some(switch) = self.views.calendar_switch.clone() {
            switch
        } else {
            let mode = self.views.calendar_mode;
            let switch = cx.new(|cx| {
                Segmented::new(cx)
                    .with_choices(vec![
                        PickChoice::new("month", "Month"),
                        PickChoice::new("week", "Week"),
                    ])
                    .with_chosen(if mode == CalendarMode::Week {
                        "week"
                    } else {
                        "month"
                    })
            });
            let events = cx.subscribe_in(
                &switch,
                window,
                |this: &mut ListView, _, event: &SegmentedEvent, window, cx| {
                    let SegmentedEvent::Picked(key) = event;
                    let mode = match key.as_ref() {
                        "week" => CalendarMode::Week,
                        _ => CalendarMode::Month,
                    };
                    this.choose_calendar_mode(mode, window, cx);
                },
            );
            self.views.calendar_switch = Some(switch.clone());
            self.views.calendar_switch_events = Some(events);
            switch
        };
        let chosen = calendar_mode_key(self.views.calendar_mode);
        switch.update(cx, |switch, cx| {
            switch.set_chosen(Some(SharedString::from(chosen)), cx)
        });
        switch
    }

    /// Shows the month or the week.
    fn choose_calendar_mode(
        &mut self,
        mode: CalendarMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.views.calendar_mode == mode {
            return;
        }
        self.views.calendar_shown.clear();
        self.views.calendar_include.clear();
        self.views.calendar_more_loading = None;
        let today = self.calendar_today(cx);
        match mode {
            CalendarMode::Week => {
                let anchor = if let Some(entry) = self.views.calendar_view.as_ref() {
                    entry.view.read(cx).week_anchor_day(today.as_deref())
                } else {
                    today.unwrap_or_default()
                };
                self.views.calendar_mode = CalendarMode::Week;
                let view = self.ensure_week_view(window, cx);
                let (first, last) = view.read(cx).shown_span();
                if list_calendar::week_span(&anchor).is_some_and(|span| span != (first, last)) {
                    view.update(cx, |view, cx| view.show_week(&anchor, cx));
                }
            }
            CalendarMode::Month => {
                let week = self
                    .views
                    .week_view
                    .as_ref()
                    .map(|view| view.read(cx).shown_span());
                self.views.calendar_mode = CalendarMode::Month;
                let view = self.ensure_calendar_view(window, cx);
                // A week in two months goes back to the one of them it came from.
                if let Some((first_day, last_day)) = week
                    && last_day[..7] != view.read(cx).shown_month()
                {
                    let month = first_day[..7].to_string();
                    view.update(cx, |view, cx| view.show_month(&month, cx));
                }
            }
        }
        self.reload_calendar(cx);
        cx.notify();
    }

    /// The board view, made the first time the board is shown.
    fn ensure_board_view(&mut self, cx: &mut Context<Self>) -> Entity<BoardView> {
        if let Some(entry) = self.views.board_view.as_ref() {
            return entry.view.clone();
        }
        let block = self
            .views
            .board_block
            .clone()
            .unwrap_or_else(empty_board_block);
        let view = cx.new(|cx| BoardView::new(block, cx));
        let events = cx.subscribe(&view, |this: &mut ListView, _, event: &BoardEvent, cx| {
            this.board_event(event, cx);
        });
        self.views.board_view = Some(BoardEntry {
            view: view.clone(),
            _events: events,
        });
        view
    }

    /// Takes what the calendar tells the list.
    fn calendar_event(
        &mut self,
        event: &CalendarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CalendarEvent::Opened(at) => cx.emit(ListEvent::Opened(at.clone())),
            CalendarEvent::AddOn { day } => {
                let Some(field) = self
                    .views
                    .calendar
                    .as_ref()
                    .and_then(|calendar| calendar.add.as_ref())
                    .map(|add| add.field.clone())
                else {
                    return;
                };
                self.open_new_row_with_values(&[(&field, day.as_str())], window, cx);
            }
            CalendarEvent::Moved { row, day } => {
                self.include_calendar_row(row);
                let change = {
                    let Some(calendar) = self.views.calendar.as_ref() else {
                        return;
                    };
                    let Some(move_day) = calendar.move_day.as_ref() else {
                        return;
                    };
                    let Some(item) = calendar_row(calendar, row) else {
                        return;
                    };
                    list_calendar::move_change(move_day, item, day, None)
                };
                if let Some(change) = change {
                    self.send_changes(vec![change], ChangeOutcome::MoveItem, cx);
                }
            }
            CalendarEvent::ShowMore { day } => {
                let offset = self
                    .views
                    .calendar
                    .as_ref()
                    .and_then(|calendar| calendar.days.iter().find(|page| page.day == *day))
                    .map(|page| page.items.len() as u32)
                    .unwrap_or(0);
                self.calendar_more(
                    day,
                    offset.saturating_add(blank_core::CALENDAR_MORE_ITEMS),
                    cx,
                );
            }
        }
    }

    /// Takes what the board tells the list.
    fn board_event(&mut self, event: &BoardEvent, cx: &mut Context<Self>) {
        match event {
            BoardEvent::Opened(at) => cx.emit(ListEvent::Opened(at.clone())),
            BoardEvent::Moved {
                card,
                table,
                column,
                value,
            } => {
                if let Some(row) = &card.row
                    && !self.views.board_include.contains(row)
                {
                    self.views.board_include.push(row.clone());
                }
                let Some(Json::Object(key)) = card.row.clone() else {
                    return;
                };
                let value = if value == NOT_SET_VALUE {
                    Json::Null
                } else {
                    Json::String(value.clone())
                };
                let mut set = JsonMap::new();
                set.insert(column.clone(), value);
                let mut change = JsonMap::new();
                change.insert("op".to_string(), Json::String("update".to_string()));
                change.insert("table".to_string(), Json::String(table.clone()));
                change.insert("key".to_string(), Json::Object(key));
                change.insert("set".to_string(), Json::Object(set));
                self.send_changes(vec![Json::Object(change)], ChangeOutcome::MoveCard, cx);
            }
            BoardEvent::ShowMore { value } => self.board_more(value, cx),
        }
    }

    /// Reads the next cards of the board column whose value is `value`, keeping its button
    /// dimmed until they arrive.
    fn board_more(&mut self, value: &str, cx: &mut Context<Self>) {
        let column_value = (value != NOT_SET_VALUE).then(|| value.to_string());
        let count = self
            .views
            .board
            .as_ref()
            .and_then(|board| {
                board
                    .columns
                    .iter()
                    .find(|column| column.value == column_value)
            })
            .map(|column| (column.count, column.cards.len() as u64));
        let Some((count, shown)) = count else {
            self.cancel_more(value, cx);
            return;
        };
        let remaining = count.saturating_sub(shown);
        let (Some(store), Some(list)) = (self.store.clone(), self.list_id.clone()) else {
            self.cancel_more(value, cx);
            return;
        };
        if remaining == 0 {
            self.cancel_more(value, cx);
            return;
        }
        let offset = self
            .views
            .board_shown
            .get(&column_value)
            .copied()
            .unwrap_or(blank_core::BOARD_CARDS);
        let step = remaining.min(u64::from(blank_core::BOARD_CARDS)) as u32;
        let attempt = self.views.board_reads;
        let scope = if self.board_by_scope() {
            None
        } else {
            self.scope.clone()
        };
        let query = self.current_choices().query();
        let asked = store.read(cx).board_more(
            &list,
            scope.as_deref(),
            query.search.as_deref(),
            query.filters,
            column_value.clone(),
            offset,
            step,
            cx,
        );
        let Some(asked) = asked else {
            self.cancel_more(value, cx);
            return;
        };
        self.views.board_more_loading.push(column_value.clone());
        let dimmed = value.to_string();
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                this.board_more_finished(&list, attempt, column_value, &dimmed, answer, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Stops dimming a column's button after its read could not go ahead.
    fn cancel_more(&mut self, value: &str, cx: &mut Context<Self>) {
        let column_value = (value != NOT_SET_VALUE).then(|| value.to_string());
        self.views
            .board_more_loading
            .retain(|column| column != &column_value);
        if let Some(entry) = self.views.board_view.as_ref() {
            entry
                .view
                .update(cx, |view, cx| view.cancel_more(value, cx));
        }
        cx.notify();
    }

    /// Adds the next cards of a column under the ones shown, keeping what is on screen.
    fn board_more_finished(
        &mut self,
        list: &str,
        attempt: u64,
        column_value: Option<String>,
        dimmed: &str,
        answer: anyhow::Result<BoardPage>,
        cx: &mut Context<Self>,
    ) {
        if self.list_id.as_deref() != Some(list) || self.views.board_reads != attempt {
            return;
        }
        self.views
            .board_more_loading
            .retain(|column| column != &column_value);
        let Ok(page) = answer else {
            self.cancel_more(dimmed, cx);
            return;
        };
        let Some(incoming) = page.columns.first() else {
            self.cancel_more(dimmed, cx);
            return;
        };
        let raw_len = incoming.cards.len() as u32;
        let incoming_count = incoming.count;
        let incoming_cards = incoming.cards.clone();
        let Some(board) = self.views.board.as_mut() else {
            return;
        };
        let Some(column_index) = board
            .columns
            .iter()
            .position(|column| column.value == column_value)
        else {
            self.cancel_more(dimmed, cx);
            return;
        };
        let column = &mut board.columns[column_index];
        let mut added = Vec::new();
        for card in &incoming_cards {
            let duplicate = card.row_key.as_ref().is_some_and(|key| {
                column
                    .cards
                    .iter()
                    .any(|held| held.row_key.as_ref() == Some(key))
            });
            if !duplicate {
                added.push(card.clone());
            }
        }
        column.cards.extend(added.iter().cloned());
        column.count = incoming_count;
        let previous = self
            .views
            .board_shown
            .get(&column_value)
            .copied()
            .unwrap_or(blank_core::BOARD_CARDS);
        self.views
            .board_shown
            .insert(column_value, previous.saturating_add(raw_len));
        let Some(board) = self.views.board.as_ref() else {
            return;
        };
        let block = board_block(board);
        let count = board.columns[column_index].count;
        self.views.board_block = Some(block.clone());
        let cards = match &block {
            Block::Board { columns, .. } => columns
                .get(column_index)
                .map(|column| {
                    let at = column.cards.len().saturating_sub(added.len());
                    column.cards[at..].to_vec()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        if let Some(entry) = self.views.board_view.as_ref() {
            entry.view.update(cx, |view, cx| {
                view.append_column(column_index, cards, count, cx)
            });
        }
        cx.notify();
    }

    /// The board in place of the rows and the column names.
    pub(super) fn render_board_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(problem) = self.views.board_problem.clone() {
            return read_failure(problem, cx);
        }
        let can_add = self
            .page
            .as_ref()
            .and_then(|page| page.edit.as_ref())
            .is_some_and(|edit| edit.can_add);
        let mut body = div().flex().flex_col().flex_1().min_h_0();
        if let Some(form) = self.form.clone() {
            body = body.child(
                div()
                    .flex_none()
                    .mx(px(PAGE_EDGE - 6.0))
                    .mt(px(8.0))
                    .mb(px(7.0))
                    .child(form),
            );
        }
        if self.views.board_block.is_some() {
            let view = self.ensure_board_view(cx);
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(px(ROW_EDGE))
                    .pb(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            // The board part keeps room for a title; a list's board has none.
                            .mt(px(-32.0))
                            .child(view.cached(view_style())),
                    ),
            );
        }
        if can_add && self.form.is_none() {
            body = body.child(self.board_new_row(cx));
        }
        body.into_any_element()
    }

    /// The calendar in place of the rows and the column names.
    pub(super) fn render_calendar_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(problem) = self.views.calendar_problem.clone() {
            return read_failure(problem, cx);
        }
        let can_add = self
            .page
            .as_ref()
            .and_then(|page| page.edit.as_ref())
            .is_some_and(|edit| edit.can_add);
        let mut body = div().flex().flex_col().flex_1().min_h_0();
        if let Some(form) = self.form.clone() {
            body = body.child(
                div()
                    .flex_none()
                    .mx(px(PAGE_EDGE - 6.0))
                    .mt(px(8.0))
                    .mb(px(7.0))
                    .child(form),
            );
        }
        let switch = self.calendar_heading_switch(window, cx);
        let view: AnyElement = if self.views.calendar_mode == CalendarMode::Month {
            let view = self.ensure_calendar_view(window, cx);
            view.update(cx, |view, cx| {
                view.set_heading_switch(Some(switch.clone().into()), cx)
            });
            view.cached(view_style()).into_any_element()
        } else {
            let view = self.ensure_week_view(window, cx);
            view.update(cx, |view, cx| {
                view.set_heading_switch(Some(switch.clone().into()), cx)
            });
            view.cached(view_style()).into_any_element()
        };
        body = body.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .px(px(ROW_EDGE))
                .pb(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        // The month keeps room for a title; the week starts at the same line.
                        .when(self.views.calendar_mode == CalendarMode::Month, |this| {
                            this.mt(px(-18.0))
                        })
                        .child(view),
                ),
        );
        if can_add && self.form.is_none() {
            body = body.child(self.board_new_row(cx));
        }
        body.into_any_element()
    }

    /// The `New row` line under the board, when the list lets a person add a row.
    pub(super) fn board_new_row(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let focus = self.new_row_focus.clone().unwrap_or_else(|| {
            let handle = cx.focus_handle().tab_stop(true);
            self.new_row_focus = Some(handle.clone());
            handle
        });
        div()
            .id("list-new-row")
            .w_full()
            .flex()
            .items_center()
            .h(px(sizes::ROW_HEIGHT))
            .px(px(ROW_EDGE))
            .text_body()
            .text_color(colors.soft)
            .cursor_pointer()
            .track_focus(&focus)
            .hover(move |style| style.bg(colors.hover).text_color(colors.ink))
            .on_click(cx.listener(|this, _, window, cx| this.open_new_row(window, cx)))
            .on_action(cx.listener(|this, _: &OpenRow, window, cx| {
                this.open_new_row(window, cx);
            }))
            .child("New row")
            .into_any_element()
    }

    /// Puts the keyboard on the calendar, when the list shows its calendar.
    pub(super) fn focus_calendar_first(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.shows_calendar() {
            return false;
        }
        if self.views.calendar_mode == CalendarMode::Week {
            if let Some(view) = self.views.week_view.as_ref() {
                let handle = view.read(cx).focus_handle(cx);
                handle.focus(window, cx);
                cx.notify();
            }
            return true;
        }
        if let Some(entry) = self.views.calendar_view.as_ref() {
            let handle = entry.view.read(cx).focus_handle(cx);
            handle.focus(window, cx);
            cx.notify();
        }
        true
    }

    /// Puts the keyboard on the board's first card, when the list shows its board.
    pub(super) fn focus_board_first(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.shows_board() {
            return false;
        }
        let Some(block) = self.views.board_block.clone() else {
            return true;
        };
        let Some(view) = self
            .views
            .board_view
            .as_ref()
            .map(|entry| entry.view.clone())
        else {
            return true;
        };
        // Showing an empty board forgets the keys' card, and showing the real board again
        // leaves the keys on none, so the first press lands on the first card.
        view.update(cx, |board, cx| {
            board.show(empty_board_block(), cx);
            board.show(block, cx);
        });
        let handle = view.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        handle.dispatch_action(&crate::board_view::MoveDown, window, cx);
        cx.notify();
        true
    }

    /// The switch between the list and its board or calendar, when the list declares one.
    pub(crate) fn views_switch(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_views() {
            return None;
        }
        let choices = self
            .page
            .as_ref()
            .map(|page| view_choices(&page.views))
            .unwrap_or_default();
        let switch = if let Some(switch) = self.views.switch.clone() {
            switch
        } else {
            let initial = choices.clone();
            let switch = cx.new(|cx| {
                let mut switch = Segmented::new(cx).with_choices(initial);
                for choice in VIEW_CHOICES {
                    switch = switch.with_icon(choice.key, choice.icon);
                }
                switch
            });
            let events = cx.subscribe(
                &switch,
                |this: &mut ListView, _, event: &SegmentedEvent, cx| {
                    let SegmentedEvent::Picked(key) = event;
                    this.choose_view(view_of_key(key), cx);
                },
            );
            self.views.switch = Some(switch.clone());
            self.views.switch_events = Some(events);
            switch
        };
        let narrow = self.room.width(window) < NARROW_VIEW_WIDTH;
        let chosen = key_of_view(self.shown_view());
        switch.update(cx, |switch, cx| {
            switch.set_choices(choices, cx);
            switch.set_icon_only(narrow, cx);
            switch.set_chosen(chosen.map(SharedString::from), cx);
        });
        Some(switch.into_any_element())
    }

    /// Shows `view` at once and saves it as the list's chosen view.
    fn choose_view(&mut self, view: ListViewKind, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        if !page.views.has(view) || key_of_view(view).is_none() || self.shown_view() == view {
            return;
        }
        let Some(list) = self.list_id.clone() else {
            return;
        };
        let mut look = page.look.clone();
        look.view = view;
        self.views.view_override = Some(view);
        self.views.view_saves = self.views.view_saves.wrapping_add(1);
        let attempt = self.views.view_saves;
        cx.emit(ListNotice::ViewChanged);
        cx.notify();
        let asked = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).arrange(&list, look, cx));
        let Some(asked) = asked else {
            self.revert_view(
                "Blank could not save this. Nothing was changed.".to_string(),
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.view_save_finished(&list, attempt, result, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Takes how saving a chosen view went. A refusal or failure goes back to the saved view.
    fn view_save_finished(
        &mut self,
        list: &str,
        attempt: u64,
        result: anyhow::Result<blank_protocol::Arranged>,
        cx: &mut Context<Self>,
    ) {
        if self.list_id.as_deref() != Some(list) || self.views.view_saves != attempt {
            return;
        }
        match result {
            Ok(arranged) if arranged.done => {
                tracing::info!(list, "a list's view was chosen");
            }
            Ok(arranged) => {
                tracing::info!(list, "a list's view choice was refused");
                let words = arranged.refusal.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                });
                self.revert_view(words, cx);
            }
            Err(_) => {
                tracing::warn!(list, "a list's view choice did not go through");
                self.revert_view(
                    "Blank could not save this. Nothing was changed.".to_string(),
                    cx,
                );
            }
        }
    }

    /// Puts the saved view back on screen and shows why the choice was not saved.
    fn revert_view(&mut self, words: String, cx: &mut Context<Self>) {
        self.views.view_override = None;
        cx.emit(ListNotice::ViewChanged);
        self.tell(words, ToastTone::Bad, None, cx);
        cx.notify();
    }
}

/// What the board or the calendar shows in its place when its rows could not be read.
pub(super) fn read_failure(problem: String, cx: &mut Context<ListView>) -> AnyElement {
    let colors = cx.theme().colors;
    div()
        .flex()
        .gap(px(12.0))
        .pt(px(14.0))
        .px(px(ROW_EDGE))
        .pb(px(18.0))
        .border_t_1()
        .border_color(colors.line)
        .child(
            div()
                .flex_none()
                .mt(px(4.0))
                .child(Mark::new(MarkKind::Fail)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_body()
                        .text_color(colors.bad)
                        .child("Blank could not read this list. Nothing was changed."),
                )
                .child(
                    div()
                        .mt(px(2.0))
                        .text_meta()
                        .text_color(colors.soft)
                        .child(problem),
                ),
        )
        .into_any_element()
}

/// A count written the way people write it: 1,284.
pub(super) fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The key of a calendar mode in the heading switch.
fn calendar_mode_key(mode: CalendarMode) -> &'static str {
    if mode == CalendarMode::Week {
        "week"
    } else {
        "month"
    }
}

/// One row of a calendar by its row key, among its days' items.
fn calendar_row<'a>(page: &'a CalendarPage, row: &Json) -> Option<&'a CalendarItemRow> {
    page.days
        .iter()
        .flat_map(|day| day.items.iter())
        .find(|item| item.row_key.as_ref() == Some(row))
}

/// One list calendar row as a calendar item draws it.
fn calendar_item(row: &CalendarItemRow, movable: bool) -> CalendarItem {
    let time = row.time.as_deref().filter(|time| !time.is_empty());
    let detail = match time {
        Some(time) if row.detail.is_empty() => time.to_string(),
        Some(time) => format!("{time}, {}", row.detail),
        None => row.detail.clone(),
    };
    CalendarItem {
        day: row.day.clone(),
        end: row.end_day.clone(),
        name: row.name.clone(),
        detail,
        sheet: row.opens.as_ref().map(|at| at.kind.clone()),
        key: row.opens.as_ref().map(|at| at.key.clone()),
        row: movable.then(|| row.row_key.clone()).flatten(),
    }
}

/// The calendar's rows once each, in the order the days give them.
fn unique_rows(page: &CalendarPage) -> Vec<CalendarItemRow> {
    let mut rows: Vec<CalendarItemRow> = Vec::new();
    for day in &page.days {
        for row in &day.items {
            let duplicate = match &row.row_key {
                Some(key) => rows.iter().any(|held| held.row_key.as_ref() == Some(key)),
                None => rows.contains(row),
            };
            if !duplicate {
                rows.push(row.clone());
            }
        }
    }
    calendar_view::order_items_by_time(&mut rows);
    rows
}

/// A list calendar's days with their true counts and items, as the month view draws
/// them.
fn calendar_days(page: &CalendarPage) -> Vec<CalendarDay> {
    let movable = page.move_day.is_some();
    page.days
        .iter()
        .map(|day| CalendarDay {
            day: day.day.clone(),
            count: day.count,
            items: day
                .items
                .iter()
                .map(|row| calendar_item(row, movable))
                .collect(),
        })
        .collect()
}

/// How many more items each day holds than its first ones, for the week view.
fn week_day_more(page: &CalendarPage) -> HashMap<String, u64> {
    page.days
        .iter()
        .filter_map(|day| {
            let shown = day.items.len() as u64;
            (day.count > shown).then(|| (day.day.clone(), day.count - shown))
        })
        .collect()
}

/// A calendar's items as the week view draws them.
fn week_items(page: &CalendarPage) -> Vec<WeekItem> {
    let rows = unique_rows(page);
    let movable = page.move_day.is_some();
    rows.iter()
        .map(|row| WeekItem {
            row: movable.then(|| row.row_key.clone()).flatten(),
            name: row.name.clone(),
            detail: row.detail.clone(),
            day: row.day.clone(),
            minute: row.minute,
            time: row
                .time
                .as_deref()
                .filter(|time| !time.trim().is_empty())
                .map(str::to_string),
            end_day: row.end_day.clone(),
            end_minute: row.end_minute,
            opens: row.opens.clone(),
        })
        .collect()
}

/// A calendar's items as the calendar view draws them, with included rows first.
fn calendar_block(page: &CalendarPage, include: &[Json]) -> Block {
    let rows = unique_rows(page);
    let rows: Vec<CalendarItemRow> = if include.is_empty() {
        rows
    } else {
        let (included, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| {
            row.row_key
                .as_ref()
                .is_some_and(|key| include.contains(key))
        });
        included.into_iter().chain(rest).collect()
    };
    let movable = page.move_day.is_some();
    let items = rows.iter().map(|row| calendar_item(row, movable)).collect();
    Block::Calendar {
        title: String::new(),
        items,
    }
}

/// An empty calendar block, before the calendar's rows are read.
fn empty_calendar_block() -> Block {
    Block::Calendar {
        title: String::new(),
        items: Vec::new(),
    }
}

/// An empty board block, before the board's rows are read.
fn empty_board_block() -> Block {
    Block::Board {
        title: String::new(),
        columns: Vec::new(),
        move_to: None,
    }
}

/// A board's columns of cards as the board view draws them, one column for each column
/// the board read gave, with `Not set` for the column of rows with no value.
fn board_block(page: &BoardPage) -> Block {
    let columns = page
        .columns
        .iter()
        .map(|column| BoardColumn {
            name: column
                .value
                .clone()
                .unwrap_or_else(|| NOT_SET_NAME.to_string()),
            value: column
                .value
                .clone()
                .unwrap_or_else(|| NOT_SET_VALUE.to_string()),
            cards: column
                .cards
                .iter()
                .map(|row| BoardCard {
                    name: row.name.clone(),
                    detail: row.detail.clone(),
                    amount: row.amount.clone(),
                    sheet: row.opens.as_ref().map(|at| at.kind.clone()),
                    key: row.opens.as_ref().map(|at| at.key.clone()),
                    row: row.row_key.clone(),
                })
                .collect(),
        })
        .collect();
    Block::Board {
        title: String::new(),
        columns,
        move_to: page.move_to.clone(),
    }
}
