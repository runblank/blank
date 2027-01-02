//! A calendar block drawn as a month, with each day's items and an opened day beneath it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::{Hash, Hasher},
    rc::Rc,
    time::Duration,
};

use blank_core::{Block, CALENDAR_MORE_ITEMS, CalendarItem, CalendarItemRow, Json, SheetRef};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{Button, TextStyles, UI_FONT, icons, motion, sizes, ui_font_features};
use gpui::{
    AnyElement, AnyView, App, Bounds, BoxShadow, Context, CursorStyle, DragMoveEvent, EventEmitter,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyBinding, KeyDownEvent, Pixels, Point,
    Render, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, actions, canvas, div,
    point, prelude::*, px,
};

use crate::days::{
    Day, MONTH_NAMES, WEEKDAY_NAMES, WEEKDAY_SHORT, add_days, day_text, days_from_civil,
    first_weekday, month_len, parse_day, parse_month, shift_month, shift_month_to, weekday,
    weeks_in_month,
};
use crate::room::Room;

actions!(
    calendar,
    [
        CalendarLeft,
        CalendarRight,
        CalendarUp,
        CalendarDown,
        CalendarPageUp,
        CalendarPageDown,
        CalendarHome,
        CalendarEnd,
        CalendarEnter,
        CalendarDismiss
    ]
);

/// The least height of one week's row of cells.
const MIN_WEEK_HEIGHT: f32 = 96.0;
/// The height of one row of a day's items.
const ITEM_HEIGHT: f32 = 36.0;
/// The gap between rows of a day's items.
const ITEM_GAP: f32 = 2.0;
/// The height of one bar of a multi-day item.
const BAR_HEIGHT: f32 = 22.0;
/// The height of one row of an opened day.
const OPENED_ROW_HEIGHT: f32 = 34.0;
/// The margin above a list of items, and above and below a week's bars.
const LIST_GAP: f32 = 4.0;

/// Where a key moves the keys on the month grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeysMove {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// The day the keys land on from `selected` after `step`, and whether the month turned.
fn move_day(selected: Day, step: KeysMove) -> (Day, bool) {
    let before = (selected.year, selected.month);
    let moved = match step {
        KeysMove::Left => add_days(selected, -1),
        KeysMove::Right => add_days(selected, 1),
        KeysMove::Up => add_days(selected, -7),
        KeysMove::Down => add_days(selected, 7),
        KeysMove::PageUp => shift_month(selected, -1),
        KeysMove::PageDown => shift_month(selected, 1),
        KeysMove::Home => Day { day: 1, ..selected },
        KeysMove::End => Day {
            day: month_len(selected.year, selected.month),
            ..selected
        },
    };
    let turned = (moved.year, moved.month) != before;
    (moved, turned)
}

/// The height a week's cells have for items beside its day numbers.
fn list_height(grid_height: f32, weeks: usize) -> f32 {
    if weeks == 0 {
        return 0.0;
    }
    let row_height = (grid_height - 2.0) / weeks as f32;
    let cell_height = row_height - 1.0;
    cell_height - 12.0 - 20.0 - LIST_GAP
}

/// How many rows of items fit in `height`.
fn rows_in_height(height: f32) -> usize {
    if height < ITEM_HEIGHT {
        return 0;
    }
    ((height + ITEM_GAP) / (ITEM_HEIGHT + ITEM_GAP)).floor() as usize
}

/// How many rows of items and a `more` line a week's cell holds whole when the grid is
/// `grid_height` high.
fn rows_that_fit(grid_height: f32, weeks: usize) -> usize {
    rows_in_height(list_height(grid_height, weeks))
}

/// The height that bars in `lanes` lanes take in a week.
fn bar_room(lanes: usize) -> f32 {
    if lanes == 0 {
        0.0
    } else {
        lanes as f32 * BAR_HEIGHT + (lanes - 1) as f32 * ITEM_GAP
    }
}

/// How many lanes of bars fit in `height`.
fn lanes_that_fit(height: f32) -> usize {
    if height < BAR_HEIGHT {
        return 0;
    }
    ((height + ITEM_GAP) / (BAR_HEIGHT + ITEM_GAP)).floor() as usize
}

/// Gives each bar of one week a lane, with bars that share a day under each other. The
/// spans are each bar's first and last columns in that week, in the order the bars are
/// taken. Returns each bar's lane and how many lanes the week needs.
fn place_bars(spans: &[(usize, usize)]) -> (Vec<usize>, usize) {
    let mut lanes: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut placed = Vec::with_capacity(spans.len());
    for &(first, last) in spans {
        let free = lanes.iter().position(|in_lane: &Vec<(usize, usize)>| {
            in_lane
                .iter()
                .all(|&(other_first, other_last)| other_last < first || other_first > last)
        });
        let lane = match free {
            Some(lane) => lane,
            None => {
                lanes.push(Vec::new());
                lanes.len() - 1
            }
        };
        lanes[lane].push((first, last));
        placed.push(lane);
    }
    (placed, lanes.len())
}

/// The part of a bar that lies in one week of the month's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BarPiece {
    /// The week row the piece lies in, 0 for the grid's first week.
    week: usize,
    /// The first and last columns of that week the piece covers, 0 for Monday and 6 for
    /// Sunday.
    first: usize,
    last: usize,
    /// Whether this piece holds the bar's own first day.
    rounds_start: bool,
    /// Whether this piece holds the bar's own last day.
    rounds_end: bool,
}

/// The pieces of a bar from `start` through `end`, one for each week of a grid of `weeks`
/// weeks starting on `grid_start` (a Monday), clipped to the grid.
fn bar_pieces(start: Day, end: Day, grid_start: Day, weeks: usize) -> Vec<BarPiece> {
    let grid_end = add_days(grid_start, weeks as i64 * 7 - 1);
    let first_day = start.max(grid_start);
    let last_day = end.min(grid_end);
    let mut pieces = Vec::new();
    let mut day = first_day;
    while day <= last_day {
        let offset = days_from_civil(day) - days_from_civil(grid_start);
        let week = (offset / 7) as usize;
        let week_end = add_days(grid_start, (week as i64 + 1) * 7 - 1);
        let piece_end = last_day.min(week_end);
        let end_offset = days_from_civil(piece_end) - days_from_civil(grid_start);
        pieces.push(BarPiece {
            week,
            first: (offset % 7) as usize,
            last: (end_offset % 7) as usize,
            rounds_start: day == start,
            rounds_end: piece_end == end,
        });
        day = add_days(piece_end, 1);
    }
    pieces
}

/// One item of the block, with its day already read. Items whose day cannot be read are
/// left out.
#[derive(Clone)]
struct Entry {
    day: Day,
    /// The last day the item covers; `day` for a one-day item.
    end: Day,
    item: CalendarItem,
}

impl Entry {
    /// Whether the item lasts later than its first day.
    fn is_bar(&self) -> bool {
        self.end > self.day
    }

    /// Whether the item covers `day`.
    fn covers(&self, day: Day) -> bool {
        self.day <= day && day <= self.end
    }
}

/// The items of a calendar block whose day can be read, in the order the block gives them.
fn entries_from(items: &[CalendarItem]) -> Vec<Entry> {
    items
        .iter()
        .filter_map(|item| {
            let day = parse_day(&item.day)?;
            let end = item
                .end
                .as_deref()
                .and_then(parse_day)
                .filter(|end| *end >= day)
                .unwrap_or(day);
            Some(Entry {
                day,
                end,
                item: item.clone(),
            })
        })
        .collect()
}

/// One day of a list's calendar, as the month view draws it: its true count and its first
/// items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDay {
    /// The day as `YYYY-MM-DD`.
    pub day: String,
    /// How many rows cover the day in all.
    pub count: u64,
    /// The day's first items in the calendar's order.
    pub items: Vec<CalendarItem>,
}

/// The items listed when `day` is opened: the bars covering it first, then its one-day
/// items, each in the order the block gives them.
fn rows_on_day(entries: &[Entry], day: Day) -> Vec<&Entry> {
    let mut rows: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.is_bar() && entry.covers(day))
        .collect();
    rows.extend(
        entries
            .iter()
            .filter(|entry| !entry.is_bar() && entry.day == day),
    );
    rows
}

/// What a calendar tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarEvent {
    /// Something that opens another sheet was clicked.
    Opened(SheetRef),
    /// The plus on `day` was clicked, asking to add something on that day.
    AddOn {
        /// The day as `YYYY-MM-DD`.
        day: String,
    },
    /// An item was let go on `day`, asking to move it there.
    Moved {
        /// The key of the table row behind the item.
        row: Json,
        /// The day it was let go on, as `YYYY-MM-DD`.
        day: String,
    },
    /// More of an opened day's items were asked for.
    ShowMore {
        /// The day as `YYYY-MM-DD`.
        day: String,
    },
}

/// What is being dragged from a day to another day.
#[derive(Clone)]
struct CalendarDrag {
    row: Json,
    /// The day the drag was taken at.
    day: Rc<Cell<Day>>,
    /// The item's first day.
    start: Day,
    /// The item's last day.
    end: Day,
    /// The first day of the piece the drag was taken from.
    piece_start: Day,
    /// How many days wide that piece is, or 0 when taken from an opened row.
    piece_days: usize,
    bar: bool,
    name: String,
    detail: String,
    opened: bool,
    width: Rc<Cell<f32>>,
}

impl CalendarDrag {
    /// The item's new first day when let go on `day`, if that moves it.
    fn moved_first_day(&self, day: Day) -> Option<Day> {
        let taken = self.day.get();
        if taken == day {
            return None;
        }
        let delta = days_from_civil(day) - days_from_civil(taken);
        Some(add_days(self.start, delta))
    }
}

/// The copy of an item that follows the pointer while it is dragged.
struct DragCopy {
    name: String,
    detail: String,
    opened: bool,
    bar: bool,
    width: Rc<Cell<f32>>,
}

impl Render for DragCopy {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let face = if self.opened {
            opened_row_block(&self.name, &self.detail, colors).bg(colors.bg)
        } else if self.bar {
            bar_block(&self.name, &self.detail, true, true, colors)
        } else {
            item_block(&self.name, &self.detail, colors)
        };
        div()
            .font_family(UI_FONT)
            .font_features(ui_font_features())
            .child(face.w(px(self.width.get())).shadow(vec![
                BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ]))
    }
}

/// The sheet an item opens, when it names both a kind and a key.
fn item_sheet(item: &CalendarItem) -> Option<SheetRef> {
    let kind = item.sheet.as_deref().filter(|kind| !kind.is_empty())?;
    let key = item.key.as_deref().filter(|key| !key.is_empty())?;
    Some(SheetRef {
        kind: kind.to_string(),
        key: key.to_string(),
    })
}

/// One item as drawn in a day's cell, and in its dragged copy.
fn item_block(name: &str, detail: &str, colors: ThemeColors) -> gpui::Div {
    let mut block = div()
        .flex_none()
        .h(px(ITEM_HEIGHT))
        .min_w_0()
        .flex()
        .flex_col()
        .justify_center()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(colors.fill)
        .bg(colors.fill)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(name.to_string()),
        );
    if !detail.is_empty() {
        block = block.child(
            div()
                .min_w_0()
                .truncate()
                .text_meta()
                .text_color(colors.soft_on)
                .child(detail.to_string()),
        );
    }
    block
}

/// The face of one piece of a bar, with its own rounded ends where the bar starts and ends.
fn bar_block(
    name: &str,
    detail: &str,
    rounds_start: bool,
    rounds_end: bool,
    colors: ThemeColors,
) -> gpui::Div {
    let mut block = div()
        .flex_none()
        .h(px(BAR_HEIGHT))
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(6.0))
        .border_1()
        .border_color(colors.fill)
        .bg(colors.fill)
        .when(rounds_start, |this| this.rounded_l(px(4.0)))
        .when(rounds_end, |this| this.rounded_r(px(4.0)))
        .child(
            div()
                .min_w_0()
                .flex_shrink(1.0)
                .truncate()
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(name.to_string()),
        );
    if !detail.is_empty() {
        block = block.child(
            div()
                .min_w_0()
                .flex_shrink(8.0)
                .truncate()
                .text_meta()
                .text_color(colors.soft_on)
                .child(detail.to_string()),
        );
    }
    block
}

/// One row of an opened day as drawn under the month, and in its dragged copy.
fn opened_row_block(name: &str, detail: &str, colors: ThemeColors) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.0))
        .h(px(OPENED_ROW_HEIGHT))
        .border_t_1()
        .border_color(colors.line)
        .text_body()
        .text_color(colors.soft)
        .child(
            div()
                .min_w_0()
                .truncate()
                .flex_grow(1.2)
                .flex_shrink(1.0)
                .flex_basis(gpui::relative(0.0))
                .min_w(px(120.0))
                .text_strong()
                .text_color(colors.ink)
                .child(name.to_string()),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .flex_grow(2.4)
                .flex_shrink(1.0)
                .flex_basis(gpui::relative(0.0))
                .child(detail.to_string()),
        )
}

/// The first and last days of the grid of `year` and `month` for `weeks` weeks, each
/// starting on a Monday.
fn grid_span(year: i32, month: u8, weeks: usize) -> (String, String) {
    let first = Day {
        year,
        month,
        day: 1,
    };
    let start = add_days(first, -(first_weekday(year, month) as i64));
    let end = add_days(start, weeks as i64 * 7 - 1);
    (day_text(start), day_text(end))
}

/// The first and last days, as `YYYY-MM-DD`, of the grid of the month `day` falls in,
/// when `day` is a real day.
pub fn month_span(day: &str) -> Option<(String, String)> {
    let day = parse_day(day)?;
    let weeks = weeks_in_month(day.year, day.month);
    Some(grid_span(day.year, day.month, weeks))
}

/// How many minutes into the day a time written as the list writes it is, such as `9:12 am`.
fn time_minutes(text: &str) -> Option<u16> {
    let lower = text.trim().to_ascii_lowercase();
    let (body, afternoon) = match lower.strip_suffix(" am") {
        Some(body) => (body, false),
        None => (lower.strip_suffix(" pm")?, true),
    };
    let (hour, minute) = body.split_once(':')?;
    let hour = hour.trim().parse::<u16>().ok()?;
    let minute = minute.trim().parse::<u16>().ok()?;
    if hour > 12 || minute >= 60 {
        return None;
    }
    let hour = (hour % 12) + if afternoon { 12 } else { 0 };
    Some(hour * 60 + minute)
}

/// Orders a day's rows so rows without a time stay first in their order, and rows with a
/// time follow in the order of their times, keeping the given order on equal times.
pub fn order_items_by_time(items: &mut [CalendarItemRow]) {
    items.sort_by_key(|item| match item.time.as_deref().map(str::trim) {
        Some(time) if !time.is_empty() => (true, time_minutes(time).unwrap_or(u16::MAX)),
        _ => (false, 0),
    });
}

/// Where the calendar drew things, kept for the walk-through and the pictures.
#[derive(Default)]
struct MonthScene {
    /// The cell of each day, by its `YYYY-MM-DD`.
    days: HashMap<String, Bounds<Pixels>>,
    /// Each drawn item on each day, by its row key as text and the day.
    items: HashMap<(String, String), Bounds<Pixels>>,
    previous: Option<Bounds<Pixels>>,
    next: Option<Bounds<Pixels>>,
    switch: Option<Bounds<Pixels>>,
}

/// The day written as Today's title writes it, such as `Wednesday, December 23`.
fn day_heading(day: Day) -> String {
    format!(
        "{}, {} {}",
        WEEKDAY_NAMES[weekday(day)],
        MONTH_NAMES[usize::from(day.month - 1)],
        day.day
    )
}

/// A calendar block drawn as one month, with its days and items.
pub struct CalendarView {
    title: String,
    entries: Vec<Entry>,
    today: Option<Day>,
    selected: Day,
    opened: Option<Day>,
    row_handles: Vec<FocusHandle>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    /// The height the calendar was laid out at last time, shared with its prepaint listener.
    layout_height: Rc<Cell<Option<f32>>>,
    /// The room the calendar itself has on screen.
    room: Room,
    /// The least number of week rows the calendar shows, when the page's layout gives one.
    weeks: Option<usize>,
    /// The day number chosen before turning months with Page Up or Page Down, kept while
    /// those keys only turn months.
    remembered_day: Option<u8>,
    /// Whether the keyboard was on the calendar or one of its opened day's rows.
    keyboard_inside: bool,
    /// Restores the keyboard when a focused row of the opened day is no longer drawn.
    focus_lost_subscription: Option<Subscription>,
    /// Whether a plus is shown on each day to add something on it.
    add_enabled: bool,
    /// Whether items with a row can be dragged to another day.
    move_enabled: bool,
    /// The row of the item being dragged right now.
    dragging: Option<Json>,
    /// The day under the pointer while a drag is active.
    drag_hover: Option<Day>,
    /// The day a dragged bar was taken at and its first and last days.
    drag_bar: Option<(Day, Day, Day)>,
    /// A small view to stand left of `Today` in the heading.
    heading_switch: Option<AnyView>,
    /// Where the calendar drew its days, items and buttons, for scenes.
    scene: Rc<RefCell<MonthScene>>,
    /// The list's days with their true counts and items, when this is a list's calendar.
    list_days: Option<HashMap<String, CalendarDay>>,
    /// The day whose next items are being read.
    loading_more: Option<String>,
    /// What the items and the grid are doing as they move between drawings.
    motion: CalendarMotion,
    /// Where the dragged item was pressed, counted from its top left corner.
    drag_grip: Point<Pixels>,
    /// The top left corner of the dragged item as it hangs on the pointer.
    drag_origin: Option<Point<Pixels>>,
    /// Ends a wait when the save has not moved the item in time.
    wait_task: Option<Task<()>>,
}

/// What the calendar's items and grid are doing as they move between drawings.
#[derive(Default)]
struct CalendarMotion {
    /// Items that just appeared, with a number for each appearance.
    entering: HashMap<u64, u64>,
    /// The number the next appearing item gets.
    next: u64,
    /// Whether the next drawing puts every item straight at its place.
    snap: bool,
    /// Turns made by clicking, each with the side its days come from.
    turns: u64,
    from: Option<motion::Side>,
    /// The item flying home from a dragged place, while it is drawn.
    flying: RefCell<Option<Flight>>,
    /// Number of the move a flying item started with, so it draws anew.
    flights: HashMap<u64, u64>,
    /// The number the next move gets.
    next_flight: u64,
    /// An item dropped on another day, waiting for its new place to come.
    waiting: Option<Wait>,
    /// The number the next wait gets.
    waits: u64,
}

/// An item dropped on another day, waiting for the saved items to show it moved.
struct Wait {
    id: u64,
    key: u64,
    from: Point<Pixels>,
}

/// An item starting from a point in the window and gliding home.
struct Flight {
    key: u64,
    from: Point<Pixels>,
}

impl CalendarMotion {
    /// Notes the items that are new or changed day in a new set of entries.
    fn show(&mut self, old: &[Entry], new: &[Entry]) {
        if old.is_empty() {
            self.snap = false;
            return;
        }
        let before: HashMap<u64, Day> = old
            .iter()
            .map(|entry| (entry_key(entry), entry.day))
            .collect();
        let mut after: HashMap<u64, Day> = HashMap::new();
        let mut fresh = Vec::new();
        for entry in new {
            let key = entry_key(entry);
            after.insert(key, entry.day);
            match before.get(&key) {
                Some(day) if *day == entry.day => {}
                _ => fresh.push(key),
            }
        }
        if fresh.len() * 2 > new.len().max(old.len()) && new.len() > 1 {
            self.snap = true;
            self.entering.clear();
            return;
        }
        self.snap = false;
        if let Some(wait) = self.waiting.take() {
            match after.get(&wait.key) {
                Some(day) if before.get(&wait.key) == Some(day) => {
                    self.waiting = Some(wait);
                }
                Some(_) => {
                    self.fly_home(wait.key, wait.from);
                }
                None => {}
            }
        }
        self.entering.retain(|key, _| after.contains_key(key));
        let flying = self.flying.borrow();
        let flying_key = flying.as_ref().map(|flight| flight.key);
        if let Some(flight) = flying.as_ref()
            && !after.contains_key(&flight.key)
        {
            drop(flying);
            self.flying.borrow_mut().take();
        }
        for key in fresh {
            if Some(key) == flying_key {
                self.entering.remove(&key);
                continue;
            }
            self.next = self.next.wrapping_add(1);
            self.entering.insert(key, self.next);
        }
    }

    /// Starts `key` gliding home from `from` as a newly drawn item.
    fn fly_home(&mut self, key: u64, from: Point<Pixels>) {
        self.waiting = None;
        self.entering.remove(&key);
        self.next_flight = self.next_flight.wrapping_add(1);
        self.flights.insert(key, self.next_flight);
        *self.flying.borrow_mut() = Some(Flight { key, from });
    }

    /// Waits for a saved item to show `key` at its new day.
    fn wait(&mut self, key: u64, from: Point<Pixels>) -> u64 {
        self.waits = self.waits.wrapping_add(1);
        let id = self.waits;
        self.waiting = Some(Wait { id, key, from });
        id
    }

    /// Whether `key` is waiting for its new place.
    fn is_waiting(&self, key: u64) -> bool {
        self.waiting.as_ref().is_some_and(|wait| wait.key == key)
    }

    /// The number of moves `key` has started, so a moved item draws anew.
    fn flight_generation(&self, key: u64) -> u64 {
        self.flights.get(&key).copied().unwrap_or(0)
    }

    /// Takes the flight for `key` when this is the item it belongs to.
    fn take_flight(&self, key: u64) -> Option<Point<Pixels>> {
        let mut flying = self.flying.borrow_mut();
        if flying.as_ref().is_some_and(|flight| flight.key == key) {
            flying.take().map(|flight| flight.from)
        } else {
            None
        }
    }

    /// Notes a turn made by a click toward `delta`, positive for later.
    fn turned(&mut self, delta: i32) {
        self.turns = self.turns.wrapping_add(1);
        self.from = Some(if delta < 0 {
            motion::Side::Left
        } else {
            motion::Side::Right
        });
    }
}

/// A stable key for one table row's calendar item.
fn json_key(row: &Json) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    0u8.hash(&mut hasher);
    row.to_string().hash(&mut hasher);
    hasher.finish()
}

/// A stable key for one item of the calendar.
fn entry_key(entry: &Entry) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if let Some(row) = &entry.item.row {
        0u8.hash(&mut hasher);
        row.to_string().hash(&mut hasher);
    } else {
        1u8.hash(&mut hasher);
        day_text(entry.day).hash(&mut hasher);
        entry.item.name.hash(&mut hasher);
        entry.item.detail.hash(&mut hasher);
    }
    hasher.finish()
}

impl CalendarView {
    /// Makes a view of `block` showing today's month, with the keys on today. `today` is
    /// written `YYYY-MM-DD`.
    pub fn new(block: &Block, today: &str, cx: &mut Context<Self>) -> Self {
        let (title, entries) = match block {
            Block::Calendar { title, items } => (title.clone(), entries_from(items)),
            _ => (String::new(), Vec::new()),
        };
        let today = parse_day(today);
        let selected = today
            .or_else(|| entries.first().map(|entry| entry.day))
            .unwrap_or(Day {
                year: 1970,
                month: 1,
                day: 1,
            });
        Self {
            title,
            entries,
            today,
            selected,
            opened: None,
            row_handles: Vec::new(),
            focus_handle: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            layout_height: Rc::new(Cell::new(None)),
            room: Room::new(),
            weeks: None,
            remembered_day: None,
            keyboard_inside: false,
            focus_lost_subscription: None,
            add_enabled: false,
            move_enabled: false,
            dragging: None,
            drag_hover: None,
            drag_bar: None,
            heading_switch: None,
            scene: Rc::new(RefCell::new(MonthScene::default())),
            list_days: None,
            loading_more: None,
            motion: CalendarMotion::default(),
            drag_grip: Point::default(),
            drag_origin: None,
            wait_task: None,
        }
    }

    /// Ends an earlier wait, sending its item home from where it was let go.
    fn end_waiting(&mut self, cx: &mut Context<Self>) {
        self.wait_task = None;
        if let Some(wait) = self.motion.waiting.take() {
            self.motion.fly_home(wait.key, wait.from);
            cx.notify();
        }
    }

    /// Waits for the save of a dropped item to show it at its new day.
    fn begin_wait(&mut self, key: u64, from: Point<Pixels>, cx: &mut Context<Self>) {
        let id = self.motion.wait(key, from);
        let view = cx.entity().downgrade();
        self.wait_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = view.update(cx, |this, cx| {
                if this
                    .motion
                    .waiting
                    .as_ref()
                    .is_some_and(|wait| wait.id == id)
                    && let Some(wait) = this.motion.waiting.take()
                {
                    this.motion.fly_home(wait.key, wait.from);
                    cx.notify();
                }
            });
        }));
    }

    /// Gives the view the list days with their true counts and first items.
    pub fn set_days(&mut self, days: &[CalendarDay], cx: &mut Context<Self>) {
        self.list_days = Some(
            days.iter()
                .map(|day| (day.day.clone(), day.clone()))
                .collect(),
        );
        cx.notify();
    }

    /// Forgets the list's days, for a calendar given its items by a page.
    pub fn clear_days(&mut self, cx: &mut Context<Self>) {
        if self.list_days.take().is_some() {
            cx.notify();
        }
    }

    /// Notes the day whose next items are being read, or that none are.
    pub fn set_more_loading(&mut self, day: Option<&str>, cx: &mut Context<Self>) {
        let day = day.map(str::to_string);
        if self.loading_more != day {
            self.loading_more = day;
            cx.notify();
        }
    }

    /// The opened day as `YYYY-MM-DD`, when one is open.
    pub fn opened_day(&self) -> Option<String> {
        self.opened.map(day_text)
    }

    /// Scrolls the month to the end of its content, for a picture.
    pub fn scroll_to_end_for_scene(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Opens `day` under the grid, written `YYYY-MM-DD`, for the walk-through and a click
    /// on more of a day in the week.
    pub fn open_day_for_scene(&mut self, day: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(day) = parse_day(day) {
            self.open_day(day, window, cx);
        }
    }

    /// The rows listed under the grid when `opened` is open.
    fn opened_rows(&self, opened: Day) -> Vec<Entry> {
        if let Some(days) = self.list_days.as_ref() {
            days.get(&day_text(opened))
                .map(|day| entries_from(&day.items))
                .unwrap_or_default()
        } else {
            rows_on_day(&self.entries, opened)
                .into_iter()
                .cloned()
                .collect()
        }
    }

    /// Where the cell of `day` was drawn, for the walk-through.
    pub fn day_bounds_for_scene(&self, day: &str) -> Option<Bounds<Pixels>> {
        self.scene.borrow().days.get(day).copied()
    }

    /// Where item `row` was drawn on `day`, for the walk-through.
    pub fn item_bounds_for_scene(&self, row: &Json, day: &str) -> Option<Bounds<Pixels>> {
        self.scene
            .borrow()
            .items
            .get(&(row.to_string(), day.to_string()))
            .copied()
    }

    /// Where the month's previous button was drawn, for the walk-through.
    pub fn previous_button_bounds_for_scene(&self) -> Option<Bounds<Pixels>> {
        self.scene.borrow().previous
    }

    /// Where the month's next button was drawn, for the walk-through.
    pub fn next_button_bounds_for_scene(&self) -> Option<Bounds<Pixels>> {
        self.scene.borrow().next
    }

    /// Where a choice of the heading switch was drawn, for the walk-through.
    pub fn switch_choice_point_for_scene(&self, key: &str) -> Option<Point<Pixels>> {
        let bounds = self.scene.borrow().switch?;
        let width = f32::from(bounds.size.width);
        let x = f32::from(bounds.left())
            + if key == "week" {
                width * 0.75
            } else {
                width * 0.25
            };
        Some(point(px(x), bounds.center().y))
    }

    /// Puts a small view left of `Today` in the heading, or takes it away.
    pub fn set_heading_switch(&mut self, switch: Option<AnyView>, cx: &mut Context<Self>) {
        if self.heading_switch != switch {
            self.heading_switch = switch;
            cx.notify();
        }
    }

    /// Turns to `month`, written `YYYY-MM`, without turning the stored month, for a picture.
    pub fn show_month(&mut self, month: &str, cx: &mut Context<Self>) {
        let Some((year, month)) = parse_month(month) else {
            return;
        };
        let day = match self.today {
            Some(today) if today.year == year && today.month == month => today,
            Some(today) => Day {
                year,
                month,
                day: today.day.min(month_len(year, month)),
            },
            None => Day {
                year,
                month,
                day: 1,
            },
        };
        if (self.selected.year, self.selected.month) != (year, month) {
            self.selected = day;
            self.opened = None;
            cx.notify();
        }
    }

    /// Turns dragging an item to another day on or off.
    pub fn set_move_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.move_enabled != enabled {
            self.move_enabled = enabled;
            cx.notify();
        }
    }

    /// Turns the plusses that add something on a day on or off.
    pub fn set_add_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.add_enabled != enabled {
            self.add_enabled = enabled;
            cx.notify();
        }
    }

    /// A small plus that asks to add something on `day`.
    fn add_plus(
        &self,
        id: String,
        day: Day,
        colors: ThemeColors,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let day_name = day_text(day);
        let icon_id = format!("{id}-icon");
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(CalendarEvent::AddOn {
                    day: day_name.clone(),
                });
            }))
            .child(
                gpui::svg()
                    .data(icons::PLUS)
                    .id(icon_id)
                    .flex_none()
                    .size(px(14.0))
                    .text_color(colors.soft)
                    .hover(move |style| style.text_color(colors.ink)),
            )
    }

    /// Gives the view a new block. It stays on the month it shows, keeps the keys where
    /// they are, and keeps the opened day open.
    pub fn set_block(&mut self, block: &Block, cx: &mut Context<Self>) {
        if let Block::Calendar { title, items } = block {
            let entries = entries_from(items);
            self.motion.show(&self.entries, &entries);
            self.title = title.clone();
            self.entries = entries;
            cx.notify();
        }
    }

    /// Sets the least number of week rows the calendar shows, when the page's layout gives
    /// one.
    pub fn set_weeks(&mut self, weeks: Option<usize>) {
        self.weeks = weeks;
    }

    /// The first and last days, as `YYYY-MM-DD`, of the grid the shown month covers.
    pub fn shown_span(&self) -> (String, String) {
        let year = self.selected.year;
        let month = self.selected.month;
        let weeks = weeks_in_month(year, month).max(self.weeks.unwrap_or(0));
        grid_span(year, month, weeks)
    }

    /// The month shown, written `YYYY-MM`.
    pub fn shown_month(&self) -> String {
        day_text(self.selected)[..7].to_string()
    }

    /// The day whose week the month hands over to: the opened day, today when the month
    /// shown holds it, or the month's first day.
    pub fn week_anchor_day(&self, today: Option<&str>) -> String {
        if let Some(opened) = self.opened {
            return day_text(opened);
        }
        if let Some(today) = today.and_then(parse_day)
            && today.year == self.selected.year
            && today.month == self.selected.month
        {
            return day_text(today);
        }
        day_text(Day {
            year: self.selected.year,
            month: self.selected.month,
            day: 1,
        })
    }

    /// Turns to the month `delta` months away, keeping the keys on the same day number or
    /// on the month's last day when it has fewer. Turning closes an opened day.
    fn turn_month(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.remembered_day = None;
        let moved = shift_month(self.selected, delta);
        if (moved.year, moved.month) != (self.selected.year, self.selected.month) {
            self.selected = moved;
            self.opened = None;
            self.motion.turned(delta);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Shows today's month and puts the keys on today. Turning to another month closes an
    /// opened day.
    fn go_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(today) = self.today else {
            return;
        };
        self.remembered_day = None;
        let turned = (today.year, today.month) != (self.selected.year, self.selected.month);
        if today != self.selected || turned {
            let before = (self.selected.year, self.selected.month);
            self.selected = today;
            if turned {
                self.opened = None;
                let delta = if (today.year, today.month) < before {
                    -1
                } else {
                    1
                };
                self.motion.turned(delta);
            }
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Opens `day` under the grid and puts the keys on it.
    fn open_day(&mut self, day: Day, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = day;
        self.opened = Some(day);
        self.remembered_day = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Closes the opened day.
    fn close_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Takes a click on `day`'s cell: opens the day, or closes it when it is the opened one.
    fn click_day(&mut self, day: Day, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened == Some(day) {
            self.close_opened(window, cx);
        } else {
            self.open_day(day, window, cx);
        }
    }

    /// Closes the opened day with Esc, or lets the window have Esc when no day is open. Esc
    /// while dragging cancels the drag and does nothing else.
    fn on_dismiss(&mut self, _: &CalendarDismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.dragging.is_some() {
            if let (Some(row), Some(from)) = (&self.dragging, self.drag_origin) {
                let key = json_key(row);
                self.motion.fly_home(key, from);
            }
            cx.stop_active_drag(window);
            self.dragging = None;
            self.drag_hover = None;
            self.drag_bar = None;
            cx.notify();
        } else if self.motion.waiting.is_some() {
            self.end_waiting(cx);
        } else if self.opened.is_some() {
            self.close_opened(window, cx);
        } else {
            cx.propagate();
        }
    }

    /// Moves the keys by `step`, turning to another month when they cross the month's edge.
    /// Turning closes an opened day and puts the keyboard back on the calendar. Page Up
    /// and Page Down remember the day number across turns; every other move forgets it.
    fn move_keys(&mut self, step: KeysMove, window: &mut Window, cx: &mut Context<Self>) {
        let (moved, turned) = match step {
            KeysMove::PageUp | KeysMove::PageDown => {
                let day_number = self.remembered_day.unwrap_or(self.selected.day);
                let delta = if matches!(step, KeysMove::PageUp) {
                    -1
                } else {
                    1
                };
                let moved = shift_month_to(self.selected, delta, day_number);
                let before = (self.selected.year, self.selected.month);
                self.remembered_day = Some(day_number);
                (moved, (moved.year, moved.month) != before)
            }
            _ => {
                self.remembered_day = None;
                move_day(self.selected, step)
            }
        };
        self.selected = moved;
        if turned {
            self.opened = None;
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn on_left(&mut self, _: &CalendarLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::Left, window, cx);
    }

    fn on_right(&mut self, _: &CalendarRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::Right, window, cx);
    }

    fn on_up(&mut self, _: &CalendarUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::Up, window, cx);
    }

    fn on_down(&mut self, _: &CalendarDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::Down, window, cx);
    }

    fn on_page_up(&mut self, _: &CalendarPageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::PageUp, window, cx);
    }

    fn on_page_down(&mut self, _: &CalendarPageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::PageDown, window, cx);
    }

    fn on_home(&mut self, _: &CalendarHome, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::Home, window, cx);
    }

    fn on_end(&mut self, _: &CalendarEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_keys(KeysMove::End, window, cx);
    }

    /// Opens the day the keys are on, or closes it when it is the opened one. On a focused
    /// row of the opened day, opens the row's sheet.
    fn on_enter(&mut self, _: &CalendarEnter, window: &mut Window, cx: &mut Context<Self>) {
        let opened_rows = self.opened.map_or(0, |day| self.opened_rows(day).len());
        if let Some(index) = self
            .row_handles
            .iter()
            .take(opened_rows)
            .position(|handle| handle.is_focused(window))
        {
            if let Some(sheet) = self.opened_sheet(index) {
                cx.emit(CalendarEvent::Opened(sheet));
            }
            return;
        }
        if self.opened == Some(self.selected) {
            self.opened = None;
        } else {
            self.opened = Some(self.selected);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Moves the keyboard between the calendar and the rows of the opened day.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() != "tab" {
            return;
        }
        cx.stop_propagation();
        if event.keystroke.modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
    }

    /// The sheet opened by the row at `row_index` of the opened day, when it has one.
    fn opened_sheet(&self, row_index: usize) -> Option<SheetRef> {
        let opened = self.opened?;
        self.opened_rows(opened)
            .get(row_index)
            .and_then(|entry| item_sheet(&entry.item))
    }
}

impl Focusable for CalendarView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<CalendarEvent> for CalendarView {}

impl Render for CalendarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.dragging.is_some() && !cx.has_active_drag() {
            if let (Some(row), Some(from)) = (&self.dragging, self.drag_origin) {
                let key = json_key(row);
                self.motion.fly_home(key, from);
            }
            self.dragging = None;
            self.drag_hover = None;
            self.drag_bar = None;
        }
        if self.dragging.is_some() && cx.active_drag_cursor_style() != Some(CursorStyle::ClosedHand)
        {
            cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, _window);
        }
        self.keyboard_inside = self.focus_handle.is_focused(_window)
            || self
                .row_handles
                .iter()
                .any(|handle| handle.is_focused(_window));
        if self.focus_lost_subscription.is_none() {
            self.focus_lost_subscription = Some(cx.on_focus_lost(_window, |this, window, cx| {
                if !this.keyboard_inside {
                    return;
                }
                let Some(opened) = this.opened else {
                    return;
                };
                let rows = this.opened_rows(opened).len();
                if rows == 0 {
                    window.focus(&this.focus_handle, cx);
                } else if let Some(handle) = this.row_handles.get(rows - 1) {
                    window.focus(handle, cx);
                }
            }));
        }
        {
            let mut scene = self.scene.borrow_mut();
            scene.days.clear();
            scene.items.clear();
            scene.previous = None;
            scene.next = None;
            scene.switch = None;
        }
        let colors = cx.theme().colors;
        let snap = std::mem::take(&mut self.motion.snap);
        let calendar_id = cx.entity_id().as_non_zero_u64().get();
        let year = self.selected.year;
        let month = self.selected.month;
        let len = month_len(year, month);
        let first = first_weekday(year, month);
        let weeks = weeks_in_month(year, month).max(self.weeks.unwrap_or(0));
        let min_grid_height = weeks as f32 * MIN_WEEK_HEIGHT + 2.0;
        let layout_height = self
            .layout_height
            .get()
            .unwrap_or_else(|| self.room.height(_window));
        let opened_height = match self.opened {
            None => 0.0,
            Some(day) => match self.opened_rows(day).len() {
                0 => 16.0 + 18.0 + 8.0 + 18.0,
                rows => 16.0 + 18.0 + 8.0 + OPENED_ROW_HEIGHT * rows as f32,
            },
        };
        // The title, month line and weekday line take 80 above the grid.
        let grid_height = (layout_height - 80.0 - opened_height).max(min_grid_height);
        let row_capacity = rows_that_fit(grid_height, weeks);
        let grid_start = add_days(
            Day {
                year,
                month,
                day: 1,
            },
            -(first as i64),
        );
        let mut pieces_by_week: Vec<Vec<(usize, BarPiece)>> = vec![Vec::new(); weeks];
        for (entry_index, entry) in self.entries.iter().enumerate() {
            if !entry.is_bar() {
                continue;
            }
            for piece in bar_pieces(entry.day, entry.end, grid_start, weeks) {
                if piece.week < weeks {
                    pieces_by_week[piece.week].push((entry_index, piece));
                }
            }
        }

        let title = div()
            .flex_none()
            .truncate()
            .text_strong()
            .text_color(colors.ink)
            .child(self.title.clone());

        let today_button = Button::new("calendar-today", "Today")
            .plain()
            .on_click(cx.listener(|this, _, window, cx| this.go_today(window, cx)));
        let previous_button = Button::new("calendar-previous-month", "")
            .plain()
            .icon_only(icons::CHEVRON_LEFT)
            .on_click(cx.listener(|this, _, window, cx| this.turn_month(-1, window, cx)));
        let next_button = Button::new("calendar-next-month", "")
            .plain()
            .icon_only(icons::CHEVRON_RIGHT)
            .on_click(cx.listener(|this, _, window, cx| this.turn_month(1, window, cx)));

        let has_switch = self.heading_switch.is_some();
        let controls_scene = self.scene.clone();
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .when_some(self.heading_switch.clone(), |this, switch| {
                this.child(switch)
            })
            .child(today_button)
            .child(previous_button)
            .child(next_button)
            .on_children_prepainted(move |children, _, _| {
                let mut scene = controls_scene.borrow_mut();
                let offset = usize::from(has_switch);
                if has_switch {
                    scene.switch = children.first().copied();
                }
                scene.previous = children.get(offset + 1).copied();
                scene.next = children.get(offset + 2).copied();
            });
        let month_line = div()
            .flex_none()
            .mt(px(8.0))
            .h(px(32.0))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(format!("{} {}", MONTH_NAMES[usize::from(month - 1)], year)),
            )
            .child(controls);

        let weekday_line = div()
            .flex_none()
            .h(px(22.0))
            .border_b_1()
            .border_color(colors.edge)
            .flex()
            .items_center()
            .children(WEEKDAY_SHORT.into_iter().map(|name| {
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(6.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child(name)
            }));

        let bar_covered = match (self.drag_bar, self.drag_hover) {
            (Some((taken, start, end)), Some(hovered)) => {
                let delta = days_from_civil(hovered) - days_from_civil(taken);
                if delta == 0 {
                    None
                } else {
                    Some((add_days(start, delta), add_days(end, delta)))
                }
            }
            _ => None,
        };

        let mut grid = div()
            .id("calendar-grid")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(min_grid_height));

        for (week, mut week_pieces) in pieces_by_week.into_iter().enumerate() {
            week_pieces.sort_by_key(|&(entry_index, piece)| (piece.first, entry_index));
            let spans: Vec<(usize, usize)> = week_pieces
                .iter()
                .map(|(_, piece)| (piece.first, piece.last))
                .collect();
            let (lanes, lane_count) = place_bars(&spans);
            let week_height = list_height(grid_height, weeks);
            let visible_lanes = lane_count.min(lanes_that_fit(week_height));
            let week_capacity = if visible_lanes == 0 {
                row_capacity
            } else {
                let remaining = week_height - bar_room(visible_lanes) - LIST_GAP;
                rows_in_height(remaining)
            };
            let mut row = div()
                .flex()
                .flex_1()
                .min_h(px(MIN_WEEK_HEIGHT))
                .when(visible_lanes > 0, |this| this.relative())
                .when(week + 1 < weeks, |this| {
                    this.border_b_1().border_color(colors.line)
                });
            for column in 0..7 {
                let index = week * 7 + column;
                let day_number = index as isize - first as isize + 1;
                let inside = day_number >= 1 && day_number <= isize::from(len);
                let mut cell = div()
                    .id(("calendar-cell", index))
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .when(!inside, |this| this.bg(colors.shut))
                    .when(column < 6, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .right_0()
                                .h_full()
                                .w(px(1.0))
                                .bg(colors.line),
                        )
                    });
                if inside {
                    let day = Day {
                        year,
                        month,
                        day: day_number as u8,
                    };
                    let is_today = self.today == Some(day);
                    let is_selected = self.selected == day;
                    let is_opened = self.opened == Some(day);
                    let mut inner = div()
                        .id(("calendar-cell-content", index))
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .p(px(6.0))
                        .cursor_pointer()
                        .when(is_opened || is_selected, |this| {
                            this.bg(colors.pick).rounded(px(6.0))
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.click_day(day, window, cx);
                        }))
                        .child(
                            div()
                                .flex_none()
                                .self_start()
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(17.0))
                                .text_size(px(12.0))
                                .line_height(px(17.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(colors.soft)
                                .when(is_today, |this| {
                                    this.px(px(5.0))
                                        .rounded(px(4.0))
                                        .bg(colors.now)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.on)
                                })
                                .child(day.day.to_string()),
                        );
                    if self.add_enabled {
                        let group =
                            SharedString::from(format!("calendar-day-{calendar_id}-{index}"));
                        inner = inner.group(group.clone()).child(
                            self.add_plus(
                                format!("calendar-day-add-{calendar_id}-{index}"),
                                day,
                                colors,
                                cx,
                            )
                            .absolute()
                            .top(px(3.0))
                            .right(px(3.0))
                            .size(px(20.0))
                            .opacity(0.0)
                            .group_hover(group, |style| style.opacity(1.0)),
                        );
                    }
                    if visible_lanes > 0 {
                        inner = inner.child(
                            div()
                                .flex_none()
                                .mt(px(LIST_GAP))
                                .h(px(bar_room(visible_lanes))),
                        );
                    }
                    let day_entries: Vec<&Entry> = self
                        .entries
                        .iter()
                        .filter(|entry| !entry.is_bar() && entry.day == day)
                        .collect();
                    let hidden_bars = week_pieces
                        .iter()
                        .zip(&lanes)
                        .filter(|((_, piece), lane)| {
                            **lane >= visible_lanes && piece.first <= column && column <= piece.last
                        })
                        .count();
                    let visible_bars = week_pieces
                        .iter()
                        .zip(&lanes)
                        .filter(|((_, piece), lane)| {
                            **lane < visible_lanes && piece.first <= column && column <= piece.last
                        })
                        .count();
                    let list_mode = self.list_days.is_some();
                    let (shown, more) = if list_mode {
                        let true_count = self
                            .list_days
                            .as_ref()
                            .and_then(|days| days.get(&day_text(day)))
                            .map_or(0, |page| page.count);
                        let mut slots = week_capacity;
                        let mut shown = day_entries.len().min(slots);
                        if true_count > visible_bars as u64 + shown as u64 && slots > 0 {
                            slots -= 1;
                            shown = day_entries.len().min(slots);
                        }
                        let more = true_count.saturating_sub(visible_bars as u64 + shown as u64);
                        (shown, more)
                    } else {
                        let total = day_entries.len();
                        let shown = if hidden_bars > 0 {
                            total.min(week_capacity - 1)
                        } else if total <= week_capacity {
                            total
                        } else {
                            week_capacity - 1
                        };
                        let more = hidden_bars + total - shown;
                        (shown, more as u64)
                    };
                    let space = motion::GlideSpace::new();
                    if week_capacity > 0 && (!day_entries.is_empty() || more > 0) {
                        let mut list = div()
                            .mt(px(LIST_GAP))
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(px(ITEM_GAP))
                            .min_w_0()
                            .min_h_0();
                        for (slot, entry) in day_entries.iter().take(shown).enumerate() {
                            let sheet = item_sheet(&entry.item);
                            let movable = self.move_enabled && entry.item.row.is_some();
                            let faint = (self.dragging.is_some()
                                && self.dragging == entry.item.row)
                                || self.motion.is_waiting(entry_key(entry));
                            let item_scene = self.scene.clone();
                            let item_row = entry.item.row.as_ref().map(|row| row.to_string());
                            let item_day = day_text(day);
                            let mut block =
                                item_block(&entry.item.name, &entry.item.detail, colors)
                                    .id((
                                        gpui::ElementId::from(("calendar-item", index)),
                                        slot.to_string(),
                                    ))
                                    .hover(move |style| style.border_color(colors.edge))
                                    .when(faint, |this| this.opacity(0.4));
                            if let Some(sheet) = sheet {
                                if !movable {
                                    block = block.cursor_pointer();
                                }
                                block = block.on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(CalendarEvent::Opened(sheet.clone()));
                                }));
                            }
                            let element: AnyElement = if movable {
                                let row = entry.item.row.clone().expect("an item with a row");
                                let width = Rc::new(Cell::new(0.0));
                                let measure = width.clone();
                                let entity = cx.entity().downgrade();
                                let drag = CalendarDrag {
                                    row,
                                    day: Rc::new(Cell::new(day)),
                                    start: entry.day,
                                    end: entry.end,
                                    piece_start: day,
                                    piece_days: 0,
                                    bar: false,
                                    name: entry.item.name.clone(),
                                    detail: entry.item.detail.clone(),
                                    opened: false,
                                    width: width.clone(),
                                };
                                div()
                                    .flex_none()
                                    .min_w_0()
                                    .on_children_prepainted(move |children, _, _| {
                                        if let Some(bounds) = children.first() {
                                            measure.set(f32::from(bounds.size.width));
                                            if let Some(row) = &item_row {
                                                item_scene.borrow_mut().items.insert(
                                                    (row.clone(), item_day.clone()),
                                                    *bounds,
                                                );
                                            }
                                        }
                                    })
                                    .child(block.cursor_grab().on_drag(
                                        drag,
                                        move |drag: &CalendarDrag, offset, window, cx| {
                                            let _ = entity.update(cx, |this, cx| {
                                                this.end_waiting(cx);
                                                this.dragging = Some(drag.row.clone());
                                                this.drag_hover = Some(drag.day.get());
                                                this.drag_bar = None;
                                                this.drag_grip = offset;
                                                this.drag_origin =
                                                    Some(window.mouse_position() - offset);
                                                window.focus(&this.focus_handle, cx);
                                                cx.notify();
                                            });
                                            let name = drag.name.clone();
                                            let detail = drag.detail.clone();
                                            let opened = drag.opened;
                                            let bar = drag.bar;
                                            let width = drag.width.clone();
                                            cx.new(|_| DragCopy {
                                                name,
                                                detail,
                                                opened,
                                                bar,
                                                width,
                                            })
                                        },
                                    ))
                                    .into_any_element()
                            } else {
                                block.into_any_element()
                            };
                            let key = entry_key(entry);
                            let flight = self.motion.take_flight(key);
                            let content: AnyElement = if flight.is_none()
                                && let Some(generation) = self.motion.entering.get(&key)
                            {
                                motion::Appear::new(
                                    (
                                        gpui::ElementId::from(("calendar-item-appear", key)),
                                        generation.to_string(),
                                    ),
                                    div().flex_none().w_full().min_w_0().child(element),
                                )
                                .duration(motion::QUICK)
                                .into_any_element()
                            } else {
                                element
                            };
                            let mut glided = space
                                .glide(
                                    (
                                        gpui::ElementId::from(("calendar-item-glide", key)),
                                        self.motion.flight_generation(key).to_string(),
                                    ),
                                    content,
                                )
                                .ground(colors.bg)
                                .ground_radius(px(4.0))
                                .skip(snap);
                            if let Some(from) = flight {
                                glided = glided.from(from);
                            }
                            list = list.child(glided);
                        }
                        if more > 0 {
                            let words = if list_mode {
                                grouped_number(more)
                            } else {
                                more.to_string()
                            };
                            list = list.child(
                                div()
                                    .flex_none()
                                    .h(px(ITEM_HEIGHT))
                                    .flex()
                                    .items_center()
                                    .text_meta()
                                    .text_color(colors.soft)
                                    .child(format!("{words} more")),
                            );
                        }
                        let list = space.frame(point(px(0.0), px(0.0)), list);
                        inner = inner.child(list);
                    }
                    if self.move_enabled {
                        cell =
                            cell.on_drop(cx.listener(move |this, drag: &CalendarDrag, _, cx| {
                                let from = this.drag_origin;
                                if let Some(first) = drag.moved_first_day(day) {
                                    if let Some(from) = from {
                                        let key = json_key(&drag.row);
                                        this.begin_wait(key, from, cx);
                                    }
                                    cx.emit(CalendarEvent::Moved {
                                        row: drag.row.clone(),
                                        day: day_text(first),
                                    });
                                } else if let Some(from) = from {
                                    let key = json_key(&drag.row);
                                    this.motion.fly_home(key, from);
                                }
                                this.dragging = None;
                                this.drag_hover = None;
                                this.drag_bar = None;
                                cx.notify();
                            }));
                    }
                    cell = cell.child(inner);
                    let scene_days = self.scene.clone();
                    let day_key = day_text(day);
                    cell = cell.child(
                        canvas(
                            move |bounds, _, _| {
                                scene_days.borrow_mut().days.insert(day_key.clone(), bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    );
                    if self.move_enabled {
                        let focus = colors.focus;
                        let covered =
                            bar_covered.is_some_and(|(first, last)| first <= day && day <= last);
                        cell = cell.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .when(covered, |this| this.border_2().border_color(focus))
                                .drag_over::<CalendarDrag>(move |style, drag, _, _| {
                                    if drag.day.get() != day {
                                        style.border_2().border_color(focus)
                                    } else {
                                        style
                                    }
                                }),
                        );
                    }
                    cell = cell.on_drag_move::<CalendarDrag>(cx.listener(
                        move |this, event: &DragMoveEvent<CalendarDrag>, _, cx| {
                            if !event.bounds.contains(&event.event.position) {
                                return;
                            }
                            let Some(drag) = event.dragged_item().downcast_ref::<CalendarDrag>()
                            else {
                                return;
                            };
                            this.drag_origin = Some(event.event.position - this.drag_grip);
                            let bar = drag.bar.then_some((drag.day.get(), drag.start, drag.end));
                            if this.drag_hover != Some(day) || this.drag_bar != bar {
                                this.drag_hover = Some(day);
                                this.drag_bar = bar;
                                cx.notify();
                            }
                        },
                    ));
                }
                row = row.child(cell);
            }
            if visible_lanes > 0 {
                let bar_space = motion::GlideSpace::new();
                let mut overlay = div()
                    .absolute()
                    .top(px(27.0))
                    .left_0()
                    .right_0()
                    .h(px(bar_room(visible_lanes)));
                for ((entry_index, piece), lane) in week_pieces.iter().zip(lanes) {
                    if lane >= visible_lanes {
                        continue;
                    }
                    let entry = &self.entries[*entry_index];
                    let left = piece.first as f32 / 7.0;
                    let width = (piece.last - piece.first + 1) as f32 / 7.0;
                    let movable = self.move_enabled && entry.item.row.is_some();
                    let faint = (self.dragging.is_some() && self.dragging == entry.item.row)
                        || self.motion.is_waiting(entry_key(entry));
                    let mut face = bar_block(
                        &entry.item.name,
                        &entry.item.detail,
                        piece.rounds_start,
                        piece.rounds_end,
                        colors,
                    )
                    .id((
                        gpui::ElementId::from(("calendar-bar", *entry_index)),
                        piece.week.to_string(),
                    ))
                    .hover(move |style| style.border_color(colors.edge))
                    .when(faint, |this| this.opacity(0.4));
                    if let Some(sheet) = item_sheet(&entry.item) {
                        if !movable {
                            face = face.cursor_pointer();
                        }
                        face = face.on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(CalendarEvent::Opened(sheet.clone()));
                        }));
                    }
                    let mut slot = div()
                        .absolute()
                        .top(px(lane as f32 * (BAR_HEIGHT + ITEM_GAP)))
                        .left(gpui::relative(left))
                        .w(gpui::relative(width))
                        .h(px(BAR_HEIGHT))
                        .px(px(6.0));
                    if movable {
                        let row = entry.item.row.clone().expect("a bar with a row");
                        let measure_width = Rc::new(Cell::new(0.0));
                        let measure = measure_width.clone();
                        let entity = cx.entity().downgrade();
                        let piece_start =
                            add_days(grid_start, week as i64 * 7 + piece.first as i64);
                        let piece_days = piece.last - piece.first + 1;
                        let piece_day_names: Vec<String> = (piece.first..=piece.last)
                            .map(|col| day_text(add_days(grid_start, week as i64 * 7 + col as i64)))
                            .collect();
                        let bar_scene = self.scene.clone();
                        let bar_row = row.to_string();
                        let drag = CalendarDrag {
                            row,
                            day: Rc::new(Cell::new(piece_start)),
                            start: entry.day,
                            end: entry.end,
                            piece_start,
                            piece_days,
                            bar: true,
                            name: entry.item.name.clone(),
                            detail: entry.item.detail.clone(),
                            opened: false,
                            width: measure_width,
                        };
                        slot = slot
                            .on_children_prepainted(move |children, _, _| {
                                if let Some(bounds) = children.first() {
                                    measure.set(f32::from(bounds.size.width));
                                    let mut scene = bar_scene.borrow_mut();
                                    for day_name in &piece_day_names {
                                        scene
                                            .items
                                            .insert((bar_row.clone(), day_name.clone()), *bounds);
                                    }
                                }
                            })
                            .child(face.cursor_grab().on_drag(
                                drag,
                                move |drag: &CalendarDrag, offset, window, cx| {
                                    if drag.piece_days > 1 {
                                        let face_width = drag.width.get();
                                        let cell_width =
                                            (face_width + 12.0) / drag.piece_days as f32;
                                        let index = (((f32::from(offset.x) + 6.0) / cell_width)
                                            .floor()
                                            as i64)
                                            .clamp(0, drag.piece_days as i64 - 1);
                                        drag.day.set(add_days(drag.piece_start, index));
                                    }
                                    let _ = entity.update(cx, |this, cx| {
                                        let taken = drag.day.get();
                                        this.end_waiting(cx);
                                        this.dragging = Some(drag.row.clone());
                                        this.drag_hover = Some(taken);
                                        this.drag_bar = Some((taken, drag.start, drag.end));
                                        this.drag_grip = offset;
                                        this.drag_origin = Some(window.mouse_position() - offset);
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    });
                                    let name = drag.name.clone();
                                    let detail = drag.detail.clone();
                                    let opened = drag.opened;
                                    let bar = drag.bar;
                                    let width = drag.width.clone();
                                    cx.new(|_| DragCopy {
                                        name,
                                        detail,
                                        opened,
                                        bar,
                                        width,
                                    })
                                },
                            ));
                    } else {
                        slot = slot.child(face);
                    }
                    let bar_key = {
                        let mut hasher = std::collections::hash_map::DefaultHasher::new();
                        entry_key(entry).hash(&mut hasher);
                        piece.week.hash(&mut hasher);
                        hasher.finish()
                    };
                    let flight = self.motion.take_flight(entry_key(entry));
                    let content: AnyElement = if flight.is_none()
                        && let Some(generation) = self.motion.entering.get(&bar_key)
                    {
                        motion::Appear::new(
                            (
                                gpui::ElementId::from(("calendar-bar-appear", bar_key)),
                                generation.to_string(),
                            ),
                            slot,
                        )
                        .duration(motion::QUICK)
                        .into_any_element()
                    } else {
                        slot.into_any_element()
                    };
                    let mut glided = bar_space
                        .glide(
                            (
                                gpui::ElementId::from(("calendar-bar-glide", bar_key)),
                                self.motion.flight_generation(entry_key(entry)).to_string(),
                            ),
                            content,
                        )
                        .ground(colors.bg)
                        .ground_radius(px(4.0))
                        .skip(snap);
                    if let Some(from) = flight {
                        glided = glided.from(from);
                    }
                    overlay = overlay.child(glided);
                }
                let overlay = bar_space.frame(point(px(0.0), px(0.0)), overlay);
                row = row.child(overlay);
            }
            grid = grid.child(row);
        }

        let grid: AnyElement = if self.motion.turns == 0 {
            grid.into_any_element()
        } else {
            motion::Appear::new(("calendar-grid-appear", self.motion.turns), grid)
                .from(self.motion.from.unwrap_or(motion::Side::Left))
                .distance(12.0)
                .duration(motion::QUICK)
                .into_any_element()
        };
        let mut content = div()
            .id("calendar-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(title)
            .child(month_line)
            .child(weekday_line)
            .child(grid);

        if let Some(opened) = self.opened {
            let rows = self.opened_rows(opened);
            let list_mode = self.list_days.is_some();
            let opened_day = day_text(opened);
            let opened_count = if list_mode {
                self.list_days
                    .as_ref()
                    .and_then(|days| days.get(&opened_day))
                    .map_or(0, |page| page.count)
            } else {
                rows.len() as u64
            };
            let count_words = if list_mode {
                grouped_number(opened_count)
            } else {
                rows.len().to_string()
            };
            while self.row_handles.len() < rows.len() {
                let index = self.row_handles.len();
                let opens = item_sheet(&rows[index].item).is_some();
                self.row_handles.push(cx.focus_handle().tab_stop(opens));
            }
            for (index, entry) in rows.iter().enumerate() {
                let opens = item_sheet(&entry.item).is_some();
                if self.row_handles[index].tab_stop != opens {
                    self.row_handles[index] = self.row_handles[index].clone().tab_stop(opens);
                }
            }
            let header = if self.add_enabled {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_strong()
                                    .text_color(colors.ink)
                                    .child(day_heading(opened)),
                            )
                            .child(
                                div()
                                    .text_meta()
                                    .text_color(colors.soft)
                                    .child(count_words.clone()),
                            ),
                    )
                    .child(
                        self.add_plus(
                            format!("calendar-add-opened-{calendar_id}"),
                            opened,
                            colors,
                            cx,
                        )
                        .size(px(18.0)),
                    )
            } else {
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .child(
                        div()
                            .text_strong()
                            .text_color(colors.ink)
                            .child(day_heading(opened)),
                    )
                    .child(
                        div()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(count_words.clone()),
                    )
            };
            let mut section = div()
                .id("calendar-opened-day")
                .flex_none()
                .flex()
                .flex_col()
                .mt(px(16.0))
                .child(header);
            if rows.is_empty() {
                section = section.child(
                    div()
                        .mt(px(8.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child("Nothing on this day."),
                );
            } else {
                for (row_index, entry) in rows.iter().enumerate() {
                    let sheet = item_sheet(&entry.item);
                    let movable = self.move_enabled && entry.item.row.is_some();
                    let faint = self.dragging.is_some() && self.dragging == entry.item.row;
                    let mut row = opened_row_block(&entry.item.name, &entry.item.detail, colors)
                        .id(("calendar-opened-row", row_index))
                        .when(row_index == 0, |this| this.mt(px(8.0)))
                        .when(faint, |this| this.opacity(0.4));
                    let handle = self.row_handles[row_index].clone();
                    row = row
                        .track_focus(&handle)
                        .on_key_down(cx.listener(Self::key_down));
                    if let Some(sheet) = sheet {
                        if !movable {
                            row = row.cursor_pointer();
                        }
                        row = row
                            .hover(move |style| style.bg(colors.hover))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(CalendarEvent::Opened(sheet.clone()));
                            }));
                    }
                    let element: AnyElement = if movable {
                        let row_value = entry.item.row.clone().expect("an item with a row");
                        let width = Rc::new(Cell::new(0.0));
                        let measure = width.clone();
                        let entity = cx.entity().downgrade();
                        let drag = CalendarDrag {
                            row: row_value,
                            day: Rc::new(Cell::new(opened)),
                            start: entry.day,
                            end: entry.end,
                            piece_start: opened,
                            piece_days: 0,
                            bar: entry.is_bar(),
                            name: entry.item.name.clone(),
                            detail: entry.item.detail.clone(),
                            opened: true,
                            width: width.clone(),
                        };
                        div()
                            .flex_none()
                            .min_w_0()
                            .on_children_prepainted(move |children, _, _| {
                                if let Some(bounds) = children.first() {
                                    measure.set(f32::from(bounds.size.width));
                                }
                            })
                            .child(row.cursor_grab().on_drag(
                                drag,
                                move |drag: &CalendarDrag, _, window, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.dragging = Some(drag.row.clone());
                                        this.drag_hover = None;
                                        this.drag_bar = if drag.bar {
                                            Some((drag.day.get(), drag.start, drag.end))
                                        } else {
                                            None
                                        };
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    });
                                    let name = drag.name.clone();
                                    let detail = drag.detail.clone();
                                    let opened = drag.opened;
                                    let bar = drag.bar;
                                    let width = drag.width.clone();
                                    cx.new(|_| DragCopy {
                                        name,
                                        detail,
                                        opened,
                                        bar,
                                        width,
                                    })
                                },
                            ))
                            .into_any_element()
                    } else {
                        row.into_any_element()
                    };
                    section = section.child(element);
                }
            }
            if list_mode && opened_count > rows.len() as u64 {
                let step = (opened_count - rows.len() as u64).min(u64::from(CALENDAR_MORE_ITEMS));
                let loading = self.loading_more.as_deref() == Some(opened_day.as_str());
                let day = opened_day.clone();
                let mut button = div()
                    .id(("calendar-show-more", opened.day as usize))
                    .w_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(sizes::CONTROL_HEIGHT))
                    .px(px(12.0))
                    .rounded(px(sizes::CORNER_CONTROL))
                    .text_button()
                    .text_color(if loading { colors.off } else { colors.ink })
                    .child(format!("Show {step} more"));
                if !loading {
                    button = button
                        .cursor_pointer()
                        .hover(move |style| style.bg(colors.fill))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(CalendarEvent::ShowMore { day: day.clone() });
                        }));
                }
                section = section.child(button);
            }
            content = content.child(section);
        }

        let layout_height = self.layout_height.clone();
        let room = self.room.clone();
        div()
            .on_children_prepainted(move |children, window, cx| {
                let Some(bounds) = children.first() else {
                    return;
                };
                let height = f32::from(bounds.size.height);
                room.fit(f32::from(bounds.size.width), height);
                let changed = layout_height
                    .get()
                    .is_none_or(|old| (old - height).abs() > 0.01);
                layout_height.set(Some(height));
                if changed {
                    window.defer(cx, |window, _cx| window.refresh());
                }
            })
            .id("calendar-view")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .size_full()
            .key_context("Calendar")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_enter))
            .on_action(cx.listener(Self::on_dismiss))
            .on_key_down(cx.listener(Self::key_down))
            .child(content)
    }
}

/// A count written the way people write it: 1,284.
pub(crate) fn grouped_number(number: u64) -> String {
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

/// Registers the calendar's key bindings under the key context `Calendar`. Call once at
/// start-up.
pub fn bind_calendar_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", CalendarLeft, Some("Calendar")),
        KeyBinding::new("right", CalendarRight, Some("Calendar")),
        KeyBinding::new("up", CalendarUp, Some("Calendar")),
        KeyBinding::new("down", CalendarDown, Some("Calendar")),
        KeyBinding::new("pageup", CalendarPageUp, Some("Calendar")),
        KeyBinding::new("pagedown", CalendarPageDown, Some("Calendar")),
        KeyBinding::new("home", CalendarHome, Some("Calendar")),
        KeyBinding::new("end", CalendarEnd, Some("Calendar")),
        KeyBinding::new("enter", CalendarEnter, Some("Calendar")),
        KeyBinding::new("escape", CalendarDismiss, Some("Calendar")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        parse_day(text).expect("a real day")
    }

    #[test]
    fn a_month_span_covers_the_whole_grid_from_monday_to_sunday() {
        assert_eq!(
            month_span("2026-12-20"),
            Some(("2026-11-30".to_string(), "2027-01-03".to_string()))
        );
        assert_eq!(
            month_span("2027-02-10"),
            Some(("2027-02-01".to_string(), "2027-02-28".to_string()))
        );
        assert_eq!(
            month_span("2026-11-01"),
            Some(("2026-10-26".to_string(), "2026-12-06".to_string()))
        );
        assert_eq!(month_span("not a day"), None);
    }

    #[test]
    fn rows_with_a_time_follow_rows_without_one_in_time_order() {
        let row = |name: &str, time: Option<&str>| CalendarItemRow {
            day: "2026-12-20".to_string(),
            time: time.map(str::to_string),
            minute: None,
            end_day: None,
            end_time: None,
            end_minute: None,
            name: name.to_string(),
            detail: String::new(),
            row_key: None,
            opens: None,
        };
        let mut items = vec![
            row("a", None),
            row("b", Some("9:12 am")),
            row("c", Some("2:00 pm")),
            row("d", None),
            row("e", Some("9:12 am")),
            row("f", Some("12:00 pm")),
            row("g", Some("12:05 am")),
        ];
        order_items_by_time(&mut items);
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["a", "d", "g", "b", "e", "f", "c"]);
    }

    #[test]
    fn bars_stack_when_they_share_a_day_and_split_at_each_week() {
        let spans = [(0, 2), (1, 3), (4, 4), (2, 2), (5, 6)];
        assert_eq!(place_bars(&spans), (vec![0, 1, 0, 2, 0], 3));

        let pieces = bar_pieces(day("2026-12-03"), day("2026-12-08"), day("2026-11-30"), 5);
        assert_eq!(
            pieces,
            vec![
                BarPiece {
                    week: 0,
                    first: 3,
                    last: 6,
                    rounds_start: true,
                    rounds_end: false,
                },
                BarPiece {
                    week: 1,
                    first: 0,
                    last: 1,
                    rounds_start: false,
                    rounds_end: true,
                },
            ]
        );
    }

    #[test]
    fn the_keys_move_by_a_day_and_a_week_and_turn_at_the_edges() {
        let (moved, turned) = move_day(day("2026-12-31"), KeysMove::Right);
        assert_eq!(moved, day("2027-01-01"));
        assert!(turned);
        let (moved, turned) = move_day(day("2026-12-01"), KeysMove::Left);
        assert_eq!(moved, day("2026-11-30"));
        assert!(turned);
        let (moved, turned) = move_day(day("2026-12-03"), KeysMove::Up);
        assert_eq!(moved, day("2026-11-26"));
        assert!(turned);
        let (moved, turned) = move_day(day("2027-01-31"), KeysMove::PageDown);
        assert_eq!(moved, day("2027-02-28"));
        assert!(turned);
        let (moved, turned) = move_day(day("2026-12-20"), KeysMove::Down);
        assert_eq!(moved, day("2026-12-27"));
        assert!(!turned);
        assert_eq!(
            move_day(day("2026-12-20"), KeysMove::Home).0,
            day("2026-12-01")
        );
        assert_eq!(
            move_day(day("2026-12-20"), KeysMove::End).0,
            day("2026-12-31")
        );
        assert_eq!(
            move_day(day("2026-12-20"), KeysMove::PageUp).0,
            day("2026-11-20")
        );
    }
}
