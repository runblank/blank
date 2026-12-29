//! A week of a calendar drawn with the hours down the side.

use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{Hash, Hasher},
    mem::MaybeUninit,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use blank_core::{Json, SheetRef};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{Button, Scrollbar, TextStyles, icons, motion};
use gpui::{
    AnyElement, AnyView, App, Bounds, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyBinding, Pixels, Point, Render, ScrollHandle, SharedString, Task, Window, actions, canvas,
    div, point, prelude::*, px, relative, size,
};

use crate::days::{
    Day, MONTH_NAMES, WEEKDAY_SHORT, add_days, day_text, days_from_civil, parse_day, weekday,
};

actions!(
    week,
    [WeekLeft, WeekRight, WeekUp, WeekDown, WeekHome, WeekDismiss]
);

/// The width of the hours gutter at the left of the week.
const GUTTER_WIDTH: f32 = 56.0;
/// The room kept at the right for the thin scrollbar.
const SCROLLBAR_ROOM: f32 = 10.0;
/// The height of one bar in the all-day line.
const ALL_DAY_BAR_HEIGHT: f32 = 22.0;
const ALL_DAY_GAP: f32 = 2.0;
const ALL_DAY_MAX_ROWS: usize = 4;
const HOUR_HEIGHT: f32 = 48.0;
const HOURS: usize = 24;
const INITIAL_HOUR: u16 = 7;
const PX_PER_MINUTE: f32 = HOUR_HEIGHT / 60.0;
const MIN_BLOCK_HEIGHT: f32 = 22.0;
const TWO_LINE_HEIGHT: f32 = 34.0;
const NOW_DOT: f32 = 6.0;
const EDGE_ZONE: f32 = 24.0;
/// The height of a day's quiet `more` line under the all-day bars.
const MORE_LINE_HEIGHT: f32 = 17.0;
const EDGE_STEP: f32 = 8.0;
/// How far above and below the hours' view the hour lines and items are drawn.
const HOUR_MARGIN: f32 = HOUR_HEIGHT;

/// One item of a week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeekItem {
    pub row: Option<Json>,
    pub name: String,
    pub detail: String,
    /// The day as `YYYY-MM-DD`.
    pub day: String,
    /// Minutes after midnight, when it has a time of day.
    pub minute: Option<u16>,
    /// The time as the list writes it, such as `9:12 am`.
    pub time: Option<String>,
    /// The day it ends, as `YYYY-MM-DD`, when it lasts longer than a day.
    pub end_day: Option<String>,
    pub end_minute: Option<u16>,
    /// What a click opens.
    pub opens: Option<SheetRef>,
}

/// What a week tells its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeekEvent {
    Opened(SheetRef),
    AddAt {
        day: String,
        minute: Option<u16>,
    },
    Moved {
        row: Json,
        day: String,
        minute: Option<u16>,
    },
    Stretched {
        row: Json,
        end_day: String,
        end_minute: u16,
    },
    Shown {
        first_day: String,
        last_day: String,
    },
    MoreOn {
        day: String,
    },
}

/// The week of `day`, starting on its Monday.
fn monday_of(day: Day) -> Day {
    add_days(day, -(weekday(day) as i64))
}

/// A month in three letters, such as `Dec`.
fn month_short(month: u8) -> &'static str {
    &MONTH_NAMES[usize::from(month - 1)][..3]
}

fn hour_words(hour: u8) -> String {
    let suffix = if hour < 12 { "am" } else { "pm" };
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{shown} {suffix}")
}

/// The time a minute after midnight is written, such as `9:12 am` or `12:00 pm`.
fn time_text(minute: u16) -> String {
    let hour = minute / 60;
    let suffix = if hour < 12 { "am" } else { "pm" };
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{shown}:{:02} {suffix}", minute % 60)
}

/// The minute after midnight of the local wall clock now.
fn local_minute() -> u16 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    #[cfg(unix)]
    {
        use std::ffi::{c_char, c_int, c_long};
        #[repr(C)]
        struct Tm {
            sec: c_int,
            min: c_int,
            hour: c_int,
            mday: c_int,
            mon: c_int,
            year: c_int,
            wday: c_int,
            yday: c_int,
            isdst: c_int,
            gmtoff: c_long,
            zone: *const c_char,
        }
        #[expect(unsafe_code, reason = "reads the local wall clock through libc")]
        unsafe extern "C" {
            fn localtime_r(timep: *const c_long, result: *mut Tm) -> *mut Tm;
        }
        let time = seconds as c_long;
        #[expect(unsafe_code, reason = "reads the local wall clock through libc")]
        let local = unsafe {
            let mut tm = MaybeUninit::<Tm>::uninit();
            if localtime_r(&time, tm.as_mut_ptr()).is_null() {
                None
            } else {
                Some(tm.assume_init())
            }
        };
        if let Some(tm) = local {
            let hour = tm.hour.clamp(0, 23) as u16;
            let minute = tm.min.clamp(0, 59) as u16;
            return hour * 60 + minute;
        }
    }
    ((seconds % 86_400) / 60) as u16
}

/// The height in the hours of a minute after midnight.
fn minute_to_y(minute: u16) -> f32 {
    f32::from(minute) * PX_PER_MINUTE
}

/// The minute after midnight, in steps of 15, that a height in the hours falls on.
fn minute_from_y(y: f32) -> u16 {
    let steps = (y / PX_PER_MINUTE / 15.0).round();
    (steps * 15.0).clamp(0.0, 1425.0) as u16
}

/// What is dragged when a week item moves.
#[derive(Clone)]
struct MoveDrag {
    index: usize,
    duration: u16,
    timed: bool,
}

#[derive(Clone)]
struct StretchDrag {
    index: usize,
    start: u16,
    end: u16,
}

struct StretchState {
    index: usize,
    start: u16,
    end: u16,
    pointer: Point<Pixels>,
}

/// A move in progress: what is dragged, how it was grabbed, and where it will land.
struct MoveState {
    drag: MoveDrag,
    grab_y: f32,
    pointer: Point<Pixels>,
    target: Option<(usize, Option<u16>)>,
}

/// The empty face that follows the pointer while a week item is dragged.
struct WeekDragGhost;

impl Render for WeekDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Keeps the bounds of an area for working out where a drag lands.
fn track_bounds(cell: Rc<RefCell<Option<Bounds<Pixels>>>>) -> AnyElement {
    canvas(
        move |bounds, _, _| *cell.borrow_mut() = Some(bounds),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// One timed item in its day's column.
struct TimedBlock {
    index: usize,
    day_index: usize,
    start: u16,
    end: u16,
    lane: usize,
    lanes: usize,
}

/// Puts overlapping intervals side by side: the lane and lane count of each.
fn side_by_side(intervals: &[(u16, u16)]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..intervals.len()).collect();
    order.sort_by_key(|&index| (intervals[index].0, intervals[index].1, index));
    let mut placed = vec![(0, 1); intervals.len()];
    let mut cluster: Vec<usize> = Vec::new();
    let mut lane_ends: Vec<u16> = Vec::new();
    let mut cluster_end = 0;
    for &index in &order {
        let (start, end) = intervals[index];
        if !cluster.is_empty() && start >= cluster_end {
            let lanes = lane_ends.len();
            for &member in &cluster {
                placed[member].1 = lanes;
            }
            cluster.clear();
            lane_ends.clear();
            cluster_end = 0;
        }
        let lane = match lane_ends.iter().position(|&lane_end| lane_end <= start) {
            Some(lane) => lane,
            None => {
                lane_ends.push(0);
                lane_ends.len() - 1
            }
        };
        lane_ends[lane] = end;
        placed[index].0 = lane;
        cluster.push(index);
        cluster_end = cluster_end.max(end);
    }
    if !cluster.is_empty() {
        let lanes = lane_ends.len();
        for &member in &cluster {
            placed[member].1 = lanes;
        }
    }
    placed
}

/// One bar in the all-day line, across the days it falls on in this week.
struct AllDayBar {
    index: usize,
    start_col: usize,
    end_col: usize,
    rounded_start: bool,
    rounded_end: bool,
    lane: usize,
}

/// The all-day bars of the shown week, each in its lane.
fn all_day_bars(items: &[WeekItem], monday: Day) -> Vec<AllDayBar> {
    let week_end = add_days(monday, 6);
    let monday_number = days_from_civil(monday);
    let mut bars = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some(day) = parse_day(&item.day) else {
            continue;
        };
        let end_day = item.end_day.as_deref().and_then(parse_day);
        let multi_day = end_day.is_some_and(|end| end > day);
        if item.minute.is_some() && !multi_day {
            continue;
        }
        let last = if multi_day {
            end_day.unwrap_or(day)
        } else {
            day
        };
        if last < monday || day > week_end {
            continue;
        }
        let first_in_week = day.max(monday);
        let last_in_week = last.min(week_end);
        bars.push(AllDayBar {
            index,
            start_col: (days_from_civil(first_in_week) - monday_number) as usize,
            end_col: (days_from_civil(last_in_week) - monday_number) as usize,
            rounded_start: day >= monday,
            rounded_end: last <= week_end,
            lane: 0,
        });
    }
    let mut lane_ends: Vec<usize> = Vec::new();
    for bar in &mut bars {
        match lane_ends.iter().position(|&last| last < bar.start_col) {
            Some(lane) => {
                lane_ends[lane] = bar.end_col;
                bar.lane = lane;
            }
            None => {
                lane_ends.push(bar.end_col);
                bar.lane = lane_ends.len() - 1;
            }
        }
    }
    bars
}

/// One bar in the all-day line.
fn all_day_bar(
    bar: &AllDayBar,
    item: &WeekItem,
    movable: bool,
    faint: bool,
    colors: ThemeColors,
    scene: Rc<RefCell<WeekScene>>,
    cx: &mut Context<WeekView>,
) -> gpui::Div {
    let radius = px(4.0);
    let left_radius = if bar.rounded_start { radius } else { px(0.0) };
    let right_radius = if bar.rounded_end { radius } else { px(0.0) };
    let left = bar.start_col as f32 / 7.0;
    let width = (bar.end_col - bar.start_col + 1) as f32 / 7.0;
    let mut face = div()
        .id(("week-all-day", bar.index))
        .occlude()
        .size_full()
        .flex()
        .items_center()
        .gap(px(6.0))
        .overflow_hidden()
        .px(px(6.0))
        .border_1()
        .border_color(colors.fill)
        .bg(colors.fill)
        .rounded_tl(left_radius)
        .rounded_bl(left_radius)
        .rounded_tr(right_radius)
        .rounded_br(right_radius)
        .hover(move |style| style.border_color(colors.edge_over))
        .when(faint, |this| this.opacity(0.4))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(item.name.clone()),
        )
        .when(!item.detail.is_empty(), |this| {
            this.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft_on)
                    .child(item.detail.clone()),
            )
        });
    if let Some(sheet) = &item.opens {
        let sheet = sheet.clone();
        face = face
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(WeekEvent::Opened(sheet.clone()));
            }));
    }
    if movable {
        let entity = cx.entity().downgrade();
        let drag = MoveDrag {
            index: bar.index,
            duration: 0,
            timed: false,
        };
        face = face
            .cursor_grab()
            .on_drag(drag, move |drag: &MoveDrag, offset, window, cx| {
                let _ = entity.update(cx, |this, cx| this.begin_move(drag, offset, window, cx));
                cx.new(|_| WeekDragGhost)
            });
    }
    face = face.on_drop(cx.listener(|this, drag: &MoveDrag, _, cx| {
        this.drop_move(drag, cx);
    }));
    let slot = div()
        .absolute()
        .top(px(bar.lane as f32 * (ALL_DAY_BAR_HEIGHT + ALL_DAY_GAP)))
        .left(relative(left))
        .w(relative(width))
        .h(px(ALL_DAY_BAR_HEIGHT))
        .px(px(1.0))
        .child(face);
    if let Some(row) = item.row.as_ref() {
        let key = row.to_string();
        slot.on_children_prepainted(move |children, _, _| {
            if let Some(bounds) = children.first() {
                scene.borrow_mut().items.insert(key.clone(), *bounds);
            }
        })
    } else {
        slot
    }
}

/// The timed items of the shown week, with the minute each starts and ends on.
fn timed_blocks(items: &[WeekItem], monday: Day) -> Vec<TimedBlock> {
    let mut blocks = Vec::new();
    let monday_number = days_from_civil(monday);
    for (index, item) in items.iter().enumerate() {
        let Some(day) = parse_day(&item.day) else {
            continue;
        };
        let Some(minute) = item.minute else {
            continue;
        };
        let offset = days_from_civil(day) - monday_number;
        if !(0..7).contains(&offset) {
            continue;
        }
        let end_day = item.end_day.as_deref().and_then(parse_day);
        if end_day.is_some_and(|end| end > day) {
            continue;
        }
        let start = minute.min(1439);
        let end = if end_day == Some(day) {
            item.end_minute
                .filter(|&end| end > start)
                .unwrap_or(start + 60)
        } else {
            start + 60
        };
        blocks.push(TimedBlock {
            index,
            day_index: offset as usize,
            start,
            end,
            lane: 0,
            lanes: 1,
        });
    }
    for day_index in 0..7 {
        let indices: Vec<usize> = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| block.day_index == day_index)
            .map(|(index, _)| index)
            .collect();
        let intervals: Vec<(u16, u16)> = indices
            .iter()
            .map(|&index| (blocks[index].start, blocks[index].end))
            .collect();
        for (&index, (lane, lanes)) in indices.iter().zip(side_by_side(&intervals)) {
            blocks[index].lane = lane;
            blocks[index].lanes = lanes;
        }
    }
    blocks
}

/// One timed item as drawn in its column.
fn timed_block(
    view: &WeekView,
    item: &WeekItem,
    block: &TimedBlock,
    colors: ThemeColors,
    cx: &mut Context<WeekView>,
) -> gpui::Div {
    let movable = view.move_enabled && item.row.is_some();
    let stretchable = view.stretch_enabled && item.row.is_some();
    let faint = view
        .move_state
        .as_ref()
        .is_some_and(|state| state.drag.index == block.index)
        || view.motion.is_waiting(week_item_key(item));
    let stretch_end = view
        .stretch_state
        .as_ref()
        .filter(|state| state.index == block.index)
        .map(|state| state.end);
    let end = stretch_end.unwrap_or(block.end);
    let height = minute_to_y(end - block.start).max(MIN_BLOCK_HEIGHT);
    let left = block.lane as f32 / block.lanes as f32;
    let width = 1.0 / block.lanes as f32;
    let time = item.time.clone().unwrap_or_else(|| time_text(block.start));
    let detail = if item.detail.is_empty() {
        time
    } else {
        format!("{time}, {}", item.detail)
    };
    let mut element = div()
        .id(("week-item", block.index))
        .occlude()
        .size_full()
        .flex()
        .flex_col()
        .justify_center()
        .overflow_hidden()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(colors.fill)
        .bg(colors.fill)
        .hover(move |style| style.border_color(colors.edge_over))
        .when(faint, |this| this.opacity(0.4))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(item.name.clone()),
        );
    if height >= TWO_LINE_HEIGHT {
        element = element.child(
            div()
                .min_w_0()
                .truncate()
                .text_meta()
                .text_color(colors.soft_on)
                .child(detail),
        );
    }
    if let Some(sheet) = &item.opens {
        let sheet = sheet.clone();
        element = element
            .cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(WeekEvent::Opened(sheet.clone()));
            }));
    }
    if movable {
        let entity = cx.entity().downgrade();
        let drag = MoveDrag {
            index: block.index,
            duration: block.end - block.start,
            timed: true,
        };
        element =
            element
                .cursor_grab()
                .on_drag(drag, move |drag: &MoveDrag, offset, window, cx| {
                    let _ = entity.update(cx, |this, cx| this.begin_move(drag, offset, window, cx));
                    cx.new(|_| WeekDragGhost)
                });
    }
    element = element
        .on_drop(cx.listener(|this, drag: &MoveDrag, _, cx| {
            this.drop_move(drag, cx);
        }))
        .on_drop(cx.listener(|this, drag: &StretchDrag, _, cx| {
            this.drop_stretch(drag, cx);
        }));
    let mut frame = div()
        .absolute()
        .top(px(minute_to_y(block.start)))
        .left(relative(left))
        .w(relative(width))
        .h(px(height))
        .px(px(1.0))
        .child(element);
    if stretchable {
        let entity = cx.entity().downgrade();
        let drag = StretchDrag {
            index: block.index,
            start: block.start,
            end: block.end,
        };
        let mut handle = div()
            .id(("week-stretch", block.index))
            .occlude()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(6.0))
            .cursor_ns_resize()
            .on_drag(drag, move |drag: &StretchDrag, offset, window, cx| {
                let _ = entity.update(cx, |this, cx| this.begin_stretch(drag, offset, window, cx));
                cx.new(|_| WeekDragGhost)
            })
            .on_drop(cx.listener(|this, drag: &StretchDrag, _, cx| {
                this.drop_stretch(drag, cx);
            }))
            .on_drop(cx.listener(|this, drag: &MoveDrag, _, cx| {
                this.drop_move(drag, cx);
            }));
        if let Some(sheet) = &item.opens {
            let sheet = sheet.clone();
            handle = handle.on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(WeekEvent::Opened(sheet.clone()));
            }));
        }
        frame = frame.child(handle);
    }
    if let Some(row) = item.row.as_ref() {
        let key = row.to_string();
        let scene = view.scene.clone();
        frame = frame.on_children_prepainted(move |children, _, _| {
            if let Some(bounds) = children.first() {
                scene.borrow_mut().items.insert(key.clone(), *bounds);
            }
        });
    }
    frame
}

/// The first minute after midnight of a timed item in the shown week, when one has a time.
fn first_timed_minute(items: &[WeekItem], monday: Day) -> Option<u16> {
    let sunday = add_days(monday, 6);
    let mut earliest = None;
    for item in items {
        let Some(day) = parse_day(&item.day) else {
            continue;
        };
        if day < monday || day > sunday {
            continue;
        }
        let Some(minute) = item.minute else {
            continue;
        };
        if item
            .end_day
            .as_deref()
            .and_then(parse_day)
            .is_some_and(|end| end > day)
        {
            continue;
        }
        let minute = minute.min(1439);
        earliest = Some(earliest.map_or(minute, |earlier: u16| earlier.min(minute)));
    }
    earliest
}

/// The hour the hours open at: 7, or the week's earliest timed item when earlier.
fn initial_hour(items: &[WeekItem], monday: Day) -> u16 {
    first_timed_minute(items, monday).map_or(INITIAL_HOUR, |minute| (minute / 60).min(INITIAL_HOUR))
}

/// The shown week in words, such as `Dec 21 to 27, 2026`.
fn week_words(monday: Day) -> String {
    let sunday = add_days(monday, 6);
    let (a, b) = (monday, sunday);
    if a.year == b.year && a.month == b.month {
        format!(
            "{} {} to {}, {}",
            month_short(a.month),
            a.day,
            b.day,
            a.year
        )
    } else if a.year == b.year {
        format!(
            "{} {} to {} {}, {}",
            month_short(a.month),
            a.day,
            month_short(b.month),
            b.day,
            a.year
        )
    } else {
        format!(
            "{} {}, {} to {} {}, {}",
            month_short(a.month),
            a.day,
            a.year,
            month_short(b.month),
            b.day,
            b.year
        )
    }
}

/// Where the week drew its items and buttons, kept for the walk-through and the pictures.
#[derive(Default)]
struct WeekScene {
    /// Each drawn item, by its row key as text.
    items: HashMap<String, Bounds<Pixels>>,
    previous: Option<Bounds<Pixels>>,
    next: Option<Bounds<Pixels>>,
    switch: Option<Bounds<Pixels>>,
}

/// A week drawn with its days across and its hours down.
pub struct WeekView {
    /// The keyboard's handle on the week.
    focus_handle: FocusHandle,
    /// Today's day, when it can be read.
    today: Option<Day>,
    /// The Monday of the shown week.
    monday: Day,
    /// The items the week draws.
    items: Vec<WeekItem>,
    scroll: ScrollHandle,
    /// The minute after midnight of the now line.
    now_minute: u16,
    /// Whether a picture scene fixed the now line's time.
    now_fixed: bool,
    /// Keeps the now line moving as time passes.
    _now_task: Option<Task<()>>,
    /// Whether a click on an empty place adds something there.
    add_enabled: bool,
    /// Whether items with a row can be dragged to another place.
    move_enabled: bool,
    /// Where the hours stand on screen, last drawn.
    hours_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// Where the all-day line stands on screen, last drawn.
    all_day_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The item being dragged, when one is.
    move_state: Option<MoveState>,
    /// The timed block having its end stretched, when one is.
    stretch_state: Option<StretchState>,
    /// Whether the lowest edge of a timed block stretches its end.
    stretch_enabled: bool,
    /// Keeps the hours following a dragged item near their top or bottom.
    edge_scroll: Option<Task<()>>,
    /// A small view to stand left of `Today` in the heading.
    heading_switch: Option<AnyView>,
    /// Where the week drew its items and buttons, for scenes.
    scene: Rc<RefCell<WeekScene>>,
    /// How many more items each day holds than it shows, by its `YYYY-MM-DD`.
    day_more: HashMap<String, u64>,
    /// What the items and the days are doing as they move between drawings.
    motion: WeekMotion,
    /// Where the dragged item was pressed, counted from its top left corner.
    drag_grip: Point<Pixels>,
    /// The top left corner of the dragged item as it hangs on the pointer.
    drag_origin: Option<Point<Pixels>>,
    /// Ends a wait when the save has not moved the item in time.
    wait_task: Option<Task<()>>,
}

/// What the week's items and days are doing as they move between drawings.
#[derive(Default)]
struct WeekMotion {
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
    /// An item dropped on another day or hour, waiting for its new place to come.
    waiting: Option<Wait>,
    /// The number the next wait gets.
    waits: u64,
}

/// An item dropped on another day or hour, waiting for the saved items to show it moved.
struct Wait {
    id: u64,
    key: u64,
    from: Point<Pixels>,
    day: String,
    minute: Option<u16>,
}

/// An item starting from a point in the window and gliding home.
struct Flight {
    key: u64,
    from: Point<Pixels>,
}

impl WeekMotion {
    /// Notes the items that are new or moved to a new place.
    fn show(&mut self, old: &[WeekItem], new: &[WeekItem]) {
        if old.is_empty() {
            self.snap = false;
            return;
        }
        let before: HashMap<u64, (&str, Option<u16>, Option<u16>)> = old
            .iter()
            .map(|item| {
                (
                    week_item_key(item),
                    (item.day.as_str(), item.minute, item.end_minute),
                )
            })
            .collect();
        let mut after = HashMap::new();
        let mut fresh = Vec::new();
        for item in new {
            let key = week_item_key(item);
            after.insert(key, (item.day.as_str(), item.minute, item.end_minute));
            match before.get(&key) {
                Some(place) if *place == (item.day.as_str(), item.minute, item.end_minute) => {}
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
            match new.iter().find(|item| week_item_key(item) == wait.key) {
                Some(item) if item.day == wait.day && item.minute == wait.minute => {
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
        let waiting_key = self.waiting.as_ref().map(|wait| wait.key);
        for key in fresh {
            if Some(key) == flying_key || Some(key) == waiting_key {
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

    /// Waits for saved items to show `key` at its new day and minute.
    fn wait(&mut self, key: u64, from: Point<Pixels>, day: String, minute: Option<u16>) -> u64 {
        self.waits = self.waits.wrapping_add(1);
        let id = self.waits;
        self.waiting = Some(Wait {
            id,
            key,
            from,
            day,
            minute,
        });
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
    fn turned(&mut self, delta: i64) {
        self.turns = self.turns.wrapping_add(1);
        self.from = Some(if delta < 0 {
            motion::Side::Left
        } else {
            motion::Side::Right
        });
    }
}

/// A stable key for one item of the week.
fn week_item_key(item: &WeekItem) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    if let Some(row) = &item.row {
        0u8.hash(&mut hasher);
        row.to_string().hash(&mut hasher);
    } else {
        1u8.hash(&mut hasher);
        item.day.hash(&mut hasher);
        item.name.hash(&mut hasher);
        item.detail.hash(&mut hasher);
        item.minute.hash(&mut hasher);
    }
    hasher.finish()
}

impl WeekView {
    /// Makes a view of the week of `today`, showing `items`. `today` is written
    /// `YYYY-MM-DD`.
    pub fn new(today: &str, items: Vec<WeekItem>, cx: &mut Context<Self>) -> Self {
        let today = parse_day(today);
        let anchor = today
            .or_else(|| items.iter().find_map(|item| parse_day(&item.day)))
            .unwrap_or(Day {
                year: 1970,
                month: 1,
                day: 1,
            });
        let monday = monday_of(anchor);
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(
            px(0.0),
            px(-(initial_hour(&items, monday) as f32 * HOUR_HEIGHT)),
        ));
        let mut view = Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            today,
            monday,
            items,
            scroll,
            now_minute: local_minute(),
            now_fixed: false,
            _now_task: None,
            add_enabled: false,
            move_enabled: false,
            hours_bounds: Rc::new(RefCell::new(None)),
            all_day_bounds: Rc::new(RefCell::new(None)),
            move_state: None,
            stretch_state: None,
            stretch_enabled: false,
            edge_scroll: None,
            heading_switch: None,
            scene: Rc::new(RefCell::new(WeekScene::default())),
            day_more: HashMap::new(),
            motion: WeekMotion::default(),
            drag_grip: Point::default(),
            drag_origin: None,
            wait_task: None,
        };
        view._now_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if !this.now_fixed {
                            let minute = local_minute();
                            if minute != this.now_minute {
                                this.now_minute = minute;
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        }));
        view
    }

    /// Ends an earlier wait, sending its item home from where it was let go.
    fn end_waiting(&mut self, cx: &mut Context<Self>) {
        self.wait_task = None;
        if let Some(wait) = self.motion.waiting.take() {
            self.motion.fly_home(wait.key, wait.from);
            cx.notify();
        }
    }

    /// Waits for the save of a dropped item to show it at its new place.
    fn begin_wait(&mut self, item: &WeekItem, from: Point<Pixels>, cx: &mut Context<Self>) {
        let key = week_item_key(item);
        let id = self.motion.wait(key, from, item.day.clone(), item.minute);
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

    /// Turns the plusses that add something on a day or hour on or off.
    pub fn set_add_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.add_enabled != enabled {
            self.add_enabled = enabled;
            cx.notify();
        }
    }

    /// Turns dragging items to another day and time on or off.
    pub fn set_move_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.move_enabled != enabled {
            self.move_enabled = enabled;
            cx.notify();
        }
    }

    /// Turns dragging the lowest edge of a timed block to stretch its end on or off.
    pub fn set_stretch_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.stretch_enabled != enabled {
            self.stretch_enabled = enabled;
            cx.notify();
        }
    }

    /// Sets the time of the now line, in minutes after midnight, for a picture scene.
    pub fn set_now(&mut self, minute: u16, cx: &mut Context<Self>) {
        self.now_fixed = true;
        let minute = minute.min(1439);
        if self.now_minute != minute {
            self.now_minute = minute;
            cx.notify();
        }
    }

    /// Where item `row` was drawn, for the walk-through.
    pub fn item_bounds_for_scene(&self, row: &Json) -> Option<Bounds<Pixels>> {
        self.scene.borrow().items.get(&row.to_string()).copied()
    }

    /// Where the half hour starting at `minute` of `day` sits in the hours, for the
    /// walk-through.
    pub fn time_bounds_for_scene(&self, day: &str, minute: u16) -> Option<Bounds<Pixels>> {
        let bounds = (*self.hours_bounds.borrow())?;
        let index = self.day_index(day)?;
        let width = f32::from(bounds.size.width) - SCROLLBAR_ROOM - GUTTER_WIDTH;
        if width <= 0.0 {
            return None;
        }
        let day_width = width / 7.0;
        let left = f32::from(bounds.left()) + GUTTER_WIDTH + index as f32 * day_width;
        let top = f32::from(bounds.top()) + f32::from(self.scroll.offset().y) + minute_to_y(minute);
        Some(Bounds {
            origin: point(px(left), px(top)),
            size: size(px(day_width), px(minute_to_y(30))),
        })
    }

    /// The middle of `day`'s cell in the all-day line, for the walk-through.
    pub fn all_day_point_for_scene(&self, day: &str) -> Option<Point<Pixels>> {
        let bounds = (*self.all_day_bounds.borrow())?;
        let index = self.day_index(day)?;
        let width = f32::from(bounds.size.width) - SCROLLBAR_ROOM - GUTTER_WIDTH;
        if width <= 0.0 {
            return None;
        }
        let day_width = width / 7.0;
        let x = f32::from(bounds.left()) + GUTTER_WIDTH + (index as f32 + 0.5) * day_width;
        let y = f32::from(bounds.top()) + f32::from(bounds.size.height) / 2.0;
        Some(point(px(x), px(y)))
    }

    /// The index of `day` in the shown week, Monday being 0.
    fn day_index(&self, day: &str) -> Option<usize> {
        let day = parse_day(day)?;
        let offset = days_from_civil(day) - days_from_civil(self.monday);
        (0..7).contains(&offset).then_some(offset as usize)
    }

    /// Where the week's previous button was drawn, for the walk-through.
    pub fn previous_button_bounds_for_scene(&self) -> Option<Bounds<Pixels>> {
        self.scene.borrow().previous
    }

    /// Where the week's next button was drawn, for the walk-through.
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

    /// Scrolls the hours to the first timed item of the shown week, or to 7 am when none
    /// has a time, for a picture.
    pub fn scroll_to_first_item_for_picture(&mut self, cx: &mut Context<Self>) {
        let minute = first_timed_minute(&self.items, self.monday).unwrap_or(INITIAL_HOUR * 60);
        self.scroll
            .set_offset(point(px(0.0), px(-(f32::from(minute) * PX_PER_MINUTE))));
        cx.notify();
    }

    /// Gives each day how many more items it holds than it shows.
    pub fn set_day_more(&mut self, more: HashMap<String, u64>, cx: &mut Context<Self>) {
        if self.day_more != more {
            self.day_more = more;
            cx.notify();
        }
    }

    /// Gives the view the items it shows next, and forgets where a moved item was put.
    pub fn set_items(&mut self, items: Vec<WeekItem>, cx: &mut Context<Self>) {
        self.motion.show(&self.items, &items);
        self.items = items;
        cx.notify();
    }

    /// The first and last days, as `YYYY-MM-DD`, of the shown week.
    pub fn shown_span(&self) -> (String, String) {
        (day_text(self.monday), day_text(add_days(self.monday, 6)))
    }

    /// Shows the week that `day` falls in, written `YYYY-MM-DD`.
    pub fn show_week(&mut self, day: &str, cx: &mut Context<Self>) {
        if let Some(day) = parse_day(day) {
            self.set_monday(monday_of(day), cx);
        }
    }

    /// Shows `monday`'s week, telling the owner when it changed.
    fn set_monday(&mut self, monday: Day, cx: &mut Context<Self>) -> bool {
        if monday == self.monday {
            return false;
        }
        self.monday = monday;
        let (first_day, last_day) = self.shown_span();
        cx.emit(WeekEvent::Shown {
            first_day,
            last_day,
        });
        cx.notify();
        true
    }

    fn move_target(&self, grab_y: f32, pointer: Point<Pixels>) -> Option<(usize, Option<u16>)> {
        let bounds = (*self.hours_bounds.borrow())?;
        let left = f32::from(bounds.left());
        let top = f32::from(bounds.top());
        let height = f32::from(bounds.size.height);
        let width = f32::from(bounds.size.width) - SCROLLBAR_ROOM - GUTTER_WIDTH;
        if width <= 0.0 || f32::from(pointer.y) < top || f32::from(pointer.y) > top + height {
            return None;
        }
        let x = f32::from(pointer.x) - left - GUTTER_WIDTH;
        if x < 0.0 || x > width {
            return None;
        }
        let day_index = ((x / (width / 7.0)).floor() as usize).min(6);
        let content_y = f32::from(pointer.y) - top - f32::from(self.scroll.offset().y);
        Some((day_index, Some(minute_from_y(content_y - grab_y))))
    }

    /// Where a dragged all-day bar lands under `pointer`, if it lands in the all-day line.
    fn bar_target(&self, pointer: Point<Pixels>) -> Option<(usize, Option<u16>)> {
        let bounds = (*self.all_day_bounds.borrow())?;
        let left = f32::from(bounds.left());
        let top = f32::from(bounds.top());
        let height = f32::from(bounds.size.height);
        let width = f32::from(bounds.size.width) - SCROLLBAR_ROOM - GUTTER_WIDTH;
        if width <= 0.0 || f32::from(pointer.y) < top || f32::from(pointer.y) > top + height {
            return None;
        }
        let x = f32::from(pointer.x) - left - GUTTER_WIDTH;
        if x < 0.0 || x > width {
            return None;
        }
        let day_index = ((x / (width / 7.0)).floor() as usize).min(6);
        Some((day_index, None))
    }

    /// Notes that an item has started being dragged.
    fn begin_move(
        &mut self,
        drag: &MoveDrag,
        offset: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_waiting(cx);
        let grab_y = f32::from(offset.y);
        let pointer = window.mouse_position();
        let target = if drag.timed {
            self.move_target(grab_y, pointer)
        } else {
            self.bar_target(pointer)
        };
        self.move_state = Some(MoveState {
            drag: drag.clone(),
            grab_y,
            pointer,
            target,
        });
        self.drag_grip = offset;
        self.drag_origin = Some(pointer - offset);
        self.edge_scroll = None;
        if drag.timed {
            self.start_edge_scroll(cx);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Which way a dragged timed block at `pointer` scrolls the hours: -1 up, 1 down.
    fn edge_scroll_dir(&self, pointer: Point<Pixels>) -> i8 {
        let Some(bounds) = *self.hours_bounds.borrow() else {
            return 0;
        };
        let x = f32::from(pointer.x);
        let y = f32::from(pointer.y);
        let left = f32::from(bounds.left());
        let right = left + f32::from(bounds.size.width);
        let top = f32::from(bounds.top());
        let bottom = top + f32::from(bounds.size.height);
        if x < left || x > right || y < top || y > bottom {
            return 0;
        }
        let offset = self.scroll.offset().y;
        let max = self.scroll.max_offset().y;
        let from_top = y - top;
        let from_bottom = bottom - y;
        let to_top = from_top <= EDGE_ZONE && offset < px(-0.5);
        let to_bottom = from_bottom <= EDGE_ZONE && offset > -max + px(0.5);
        if to_top && (!to_bottom || from_top <= from_bottom) {
            -1
        } else if to_bottom {
            1
        } else {
            0
        }
    }

    /// Keeps the hours scrolling while a dragged block stands near their edge.
    fn start_edge_scroll(&mut self, cx: &mut Context<Self>) {
        self.edge_scroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let alive = this
                    .update(cx, |this, cx| this.edge_scroll_step(cx))
                    .unwrap_or(false);
                if !alive {
                    break;
                }
            }
        }));
    }

    /// One tick of the hours following a dragged item near their top or bottom.
    fn edge_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        let (pointer, timed) = if let Some(state) = self.move_state.as_ref() {
            (state.pointer, state.drag.timed)
        } else if let Some(state) = self.stretch_state.as_ref() {
            (state.pointer, true)
        } else {
            return false;
        };
        let grab_y = self.move_state.as_ref().map_or(0.0, |state| state.grab_y);
        let dir = if timed {
            self.edge_scroll_dir(pointer)
        } else {
            0
        };
        let mut changed = false;
        if dir != 0 {
            let offset = self.scroll.offset();
            let max = self.scroll.max_offset().y;
            let next_y = (offset.y - px(EDGE_STEP * f32::from(dir))).clamp(-max, px(0.0));
            if next_y != offset.y {
                self.scroll.set_offset(point(offset.x, next_y));
                changed = true;
            }
        }
        if self.move_state.is_some() {
            let target = if timed {
                self.move_target(grab_y, pointer)
            } else {
                self.bar_target(pointer)
            };
            if let Some(state) = self.move_state.as_mut()
                && state.target != target
            {
                state.target = target;
                changed = true;
            }
        } else if let Some(start) = self.stretch_state.as_ref().map(|state| state.start) {
            let end = self.stretch_end_at(pointer, start);
            if let Some(state) = self.stretch_state.as_mut()
                && state.end != end
            {
                state.end = end;
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
        true
    }

    /// Lets a dragged item go where its preview stands, telling the owner.
    fn drop_move(&mut self, drag: &MoveDrag, cx: &mut Context<Self>) {
        let from = self.drag_origin;
        let Some((day_index, minute)) = self.move_state.as_ref().and_then(|state| state.target)
        else {
            if let (Some(from), Some(item)) = (from, self.items.get(drag.index)) {
                let key = week_item_key(item);
                self.motion.fly_home(key, from);
            }
            self.move_state = None;
            cx.notify();
            return;
        };
        let Some(item) = self.items.get(drag.index).cloned() else {
            self.move_state = None;
            cx.notify();
            return;
        };
        let day = add_days(self.monday, day_index as i64);
        if !drag.timed {
            let old_day = parse_day(&item.day);
            let row = item.row.clone();
            if old_day != Some(day)
                && let Some(row) = row
            {
                let day_text_value = day_text(day);
                if let Some(from) = from {
                    self.begin_wait(&item, from, cx);
                }
                cx.emit(WeekEvent::Moved {
                    row,
                    day: day_text_value,
                    minute: None,
                });
            } else if let Some(from) = from {
                self.motion.fly_home(week_item_key(&item), from);
            }
            self.move_state = None;
            cx.notify();
            return;
        }
        let Some(minute) = minute else {
            if let Some(from) = from {
                self.motion.fly_home(week_item_key(&item), from);
            }
            self.move_state = None;
            cx.notify();
            return;
        };
        let from_day = parse_day(&item.day);
        let from_minute = item.minute.unwrap_or(0).min(1439);
        let same_place = from_day == Some(day) && minute == minute_from_y(minute_to_y(from_minute));
        let row = item.row.clone();
        if !same_place && let Some(row) = row {
            let day_text_value = day_text(day);
            if let Some(from) = from {
                self.begin_wait(&item, from, cx);
            }
            cx.emit(WeekEvent::Moved {
                row,
                day: day_text_value,
                minute: Some(minute),
            });
        } else if let Some(from) = from {
            self.motion.fly_home(week_item_key(&item), from);
        }
        self.move_state = None;
        cx.notify();
    }

    /// The minute a stretch at `pointer` reaches for a block starting at `start`.
    fn stretch_end_at(&self, pointer: Point<Pixels>, start: u16) -> u16 {
        let Some(bounds) = *self.hours_bounds.borrow() else {
            return start + 15;
        };
        let top = f32::from(bounds.top());
        let content_y = f32::from(pointer.y) - top - f32::from(self.scroll.offset().y);
        let steps = (content_y / PX_PER_MINUTE / 15.0).round();
        let end = (steps * 15.0).clamp(0.0, 1440.0) as u16;
        end.max(start + 15).min(1440)
    }

    /// Notes that a timed block's end has started being stretched.
    fn begin_stretch(
        &mut self,
        drag: &StretchDrag,
        offset: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_waiting(cx);
        let pointer = window.mouse_position();
        self.stretch_state = Some(StretchState {
            index: drag.index,
            start: drag.start,
            end: drag.end,
            pointer,
        });
        self.drag_grip = offset;
        self.drag_origin = Some(pointer - offset);
        self.edge_scroll = None;
        self.start_edge_scroll(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Notes where the pointer stretches a timed block's end to.
    fn stretch_pointer(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(start) = self.stretch_state.as_ref().map(|state| state.start) else {
            return;
        };
        self.drag_origin = Some(pointer - self.drag_grip);
        let end = self.stretch_end_at(pointer, start);
        if let Some(state) = self.stretch_state.as_mut() {
            let mut changed = false;
            if state.pointer != pointer {
                state.pointer = pointer;
                changed = true;
            }
            if state.end != end {
                state.end = end;
                changed = true;
            }
            if changed {
                cx.notify();
            }
        }
    }

    /// Lets a stretched end go, telling the owner.
    fn drop_stretch(&mut self, drag: &StretchDrag, cx: &mut Context<Self>) {
        let Some(state) = self.stretch_state.take() else {
            return;
        };
        let Some(item) = self.items.get(drag.index) else {
            cx.notify();
            return;
        };
        let row = item.row.clone();
        if state.end != drag.end
            && let Some(row) = row
        {
            let end_day = item.day.clone();
            if let Some(item) = self.items.get_mut(drag.index) {
                item.end_day = Some(end_day.clone());
                item.end_minute = Some(state.end);
            }
            cx.emit(WeekEvent::Stretched {
                row,
                end_day,
                end_minute: state.end,
            });
        }
        cx.notify();
    }

    /// Escape puts a dragged item back where it was.
    fn on_dismiss(&mut self, _: &WeekDismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.move_state.is_some() || self.stretch_state.is_some() {
            if let (Some(index), Some(from)) = (
                self.move_state.as_ref().map(|state| state.drag.index),
                self.drag_origin,
            ) && let Some(item) = self.items.get(index)
            {
                let key = week_item_key(item);
                self.motion.fly_home(key, from);
            }
            cx.stop_active_drag(window);
            self.move_state = None;
            self.stretch_state = None;
            self.edge_scroll = None;
            cx.notify();
        } else if self.motion.waiting.is_some() {
            self.end_waiting(cx);
        } else {
            cx.propagate();
        }
    }

    fn on_left(&mut self, _: &WeekLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_week(-1, window, cx);
    }

    fn on_right(&mut self, _: &WeekRight, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_week(1, window, cx);
    }

    /// Scrolls the hours by `delta` pixels, keeping the scroll within its bounds.
    fn scroll_hours(&mut self, delta: f32, cx: &mut Context<Self>) {
        let offset = self.scroll.offset();
        let max = self.scroll.max_offset().y;
        let next_y = (offset.y + px(delta)).clamp(-max, px(0.0));
        if next_y != offset.y {
            self.scroll.set_offset(point(offset.x, next_y));
            cx.notify();
        }
    }

    fn on_up(&mut self, _: &WeekUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_hours(HOUR_HEIGHT, cx);
    }

    fn on_down(&mut self, _: &WeekDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.scroll_hours(-HOUR_HEIGHT, cx);
    }

    fn on_home(&mut self, _: &WeekHome, window: &mut Window, cx: &mut Context<Self>) {
        self.go_today(window, cx);
    }

    /// Notes where the pointer is while an item is dragged.
    fn move_pointer(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let (timed, grab_y) = match self.move_state.as_ref() {
            Some(state) => (state.drag.timed, state.grab_y),
            None => return,
        };
        self.drag_origin = Some(pointer - self.drag_grip);
        let target = if timed {
            self.move_target(grab_y, pointer)
        } else {
            self.bar_target(pointer)
        };
        if let Some(state) = self.move_state.as_mut() {
            if state.pointer != pointer {
                state.pointer = pointer;
                cx.notify();
            }
            if state.target != target {
                state.target = target;
                cx.notify();
            }
        }
    }

    /// Turns the shown week by `delta` weeks.
    fn turn_week(&mut self, delta: i64, window: &mut Window, cx: &mut Context<Self>) {
        let monday = add_days(self.monday, delta * 7);
        self.set_monday(monday, cx);
        window.focus(&self.focus_handle, cx);
    }

    /// Turns the shown week by `delta` weeks from a click, sliding the days in.
    fn turn_week_clicked(&mut self, delta: i64, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.monday;
        self.turn_week(delta, window, cx);
        if self.monday != before {
            self.motion.turned(delta);
            cx.notify();
        }
    }

    /// Shows the week with today in it from a click, sliding the days in.
    fn go_today_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.today.is_none() {
            return;
        }
        let before = self.monday;
        self.go_today(window, cx);
        if self.monday != before {
            self.motion
                .turned(if self.monday < before { -1 } else { 1 });
        }
    }

    /// Shows the week with today in it.
    fn go_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(today) = self.today else {
            return;
        };
        if self.set_monday(monday_of(today), cx) {
            window.focus(&self.focus_handle, cx);
        }
    }

    /// The day heads: each weekday's short name and the day's number.
    fn day_heads(&self, colors: ThemeColors) -> gpui::Div {
        let mut heads = div()
            .flex_none()
            .h(px(26.0))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(colors.edge)
            .pr(px(SCROLLBAR_ROOM))
            .child(div().flex_none().w(px(GUTTER_WIDTH)));
        for (index, short) in WEEKDAY_SHORT.iter().enumerate() {
            let day = add_days(self.monday, index as i64);
            let is_today = self.today == Some(day);
            heads = heads.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(6.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child(*short)
                    .child(
                        div()
                            .when(is_today, |this| {
                                this.px(px(4.0))
                                    .rounded(px(4.0))
                                    .bg(colors.now)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.on)
                            })
                            .child(day.day.to_string()),
                    ),
            );
        }
        heads
    }

    /// The all-day line under the day heads.
    fn all_day_line(&self, colors: ThemeColors, snap: bool, cx: &mut Context<Self>) -> gpui::Div {
        let bars = all_day_bars(&self.items, self.monday);
        let lanes = bars.iter().map(|bar| bar.lane + 1).max().unwrap_or(0);
        let overflow = lanes > ALL_DAY_MAX_ROWS;
        let rows = if overflow {
            ALL_DAY_MAX_ROWS
        } else {
            lanes.max(1)
        };
        let bar_height = rows as f32 * ALL_DAY_BAR_HEIGHT + (rows - 1) as f32 * ALL_DAY_GAP;
        let has_more = (0..7).any(|index| {
            let day = day_text(add_days(self.monday, index as i64));
            self.day_more.get(&day).is_some_and(|more| *more > 0)
        });
        let height = bar_height + if has_more { MORE_LINE_HEIGHT } else { 0.0 };
        let mut content = div().relative().flex_1().min_w_0().h_full();
        if self.add_enabled {
            let week_id = cx.entity_id().as_non_zero_u64().get();
            for index in 0..7 {
                let occupied: Vec<usize> = bars
                    .iter()
                    .filter(|bar| bar.start_col <= index && index <= bar.end_col)
                    .map(|bar| bar.lane)
                    .collect();
                let Some(free_lane) = (0..rows).find(|lane| !occupied.contains(lane)) else {
                    continue;
                };
                let day = day_text(add_days(self.monday, index as i64));
                let group = SharedString::from(format!("week-all-day-add-{week_id}-{index}"));
                content = content.child(
                    div()
                        .id(("week-all-day-add", index))
                        .absolute()
                        .top_0()
                        .left(relative(index as f32 / 7.0))
                        .w(relative(1.0 / 7.0))
                        .h(px(height))
                        .cursor_pointer()
                        .group(group.clone())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(WeekEvent::AddAt {
                                day: day.clone(),
                                minute: None,
                            });
                        }))
                        .child(
                            div()
                                .absolute()
                                .top(px(
                                    free_lane as f32 * (ALL_DAY_BAR_HEIGHT + ALL_DAY_GAP) + 1.0
                                ))
                                .right(px(3.0))
                                .size(px(18.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(group, |style| style.opacity(1.0))
                                .child(
                                    gpui::svg()
                                        .data(icons::PLUS)
                                        .id(format!("week-all-day-plus-{week_id}-{index}"))
                                        .size(px(14.0))
                                        .text_color(colors.soft),
                                ),
                        ),
                );
            }
        }
        let bar_space = motion::GlideSpace::new();
        for bar in &bars {
            if overflow && bar.lane >= ALL_DAY_MAX_ROWS - 1 {
                continue;
            }
            let item = &self.items[bar.index];
            let movable = self.move_enabled && item.row.is_some();
            let faint = self
                .move_state
                .as_ref()
                .is_some_and(|state| !state.drag.timed && state.drag.index == bar.index)
                || self.motion.is_waiting(week_item_key(item));
            let slot = all_day_bar(bar, item, movable, faint, colors, self.scene.clone(), cx);
            let key = week_item_key(item);
            let flight = self.motion.take_flight(key);
            let content_slot: AnyElement = if flight.is_none()
                && let Some(generation) = self.motion.entering.get(&key)
            {
                motion::Appear::new(
                    (
                        gpui::ElementId::from(("week-bar-appear", key)),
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
                        gpui::ElementId::from(("week-bar-glide", key)),
                        self.motion.flight_generation(key).to_string(),
                    ),
                    content_slot,
                )
                .ground(colors.bg)
                .ground_radius(px(4.0))
                .skip(snap);
            if let Some(from) = flight {
                glided = glided.from(from);
            }
            content = content.child(glided);
        }
        if let Some(state) = self.move_state.as_ref()
            && !state.drag.timed
            && let Some((day_index, _)) = state.target
            && let Some(item) = self.items.get(state.drag.index)
        {
            let span = match (
                parse_day(&item.day),
                item.end_day.as_deref().and_then(parse_day),
            ) {
                (Some(start), Some(end)) if end > start => {
                    (days_from_civil(end) - days_from_civil(start)) as usize
                }
                _ => 0,
            };
            let end_col = (day_index + span).min(6);
            let left = day_index as f32 / 7.0;
            let width = (end_col - day_index + 1) as f32 / 7.0;
            let lane = bars
                .iter()
                .find(|bar| bar.index == state.drag.index)
                .map_or(0, |bar| bar.lane.min(rows.saturating_sub(1)));
            content = content.child(
                div()
                    .absolute()
                    .top(px(lane as f32 * (ALL_DAY_BAR_HEIGHT + ALL_DAY_GAP)))
                    .left(relative(left))
                    .w(relative(width))
                    .h(px(ALL_DAY_BAR_HEIGHT))
                    .px(px(1.0))
                    .child(
                        div()
                            .size_full()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(colors.edge)
                            .bg(colors.fill)
                            .opacity(0.55),
                    ),
            );
        }
        for index in 0..7usize {
            let day = day_text(add_days(self.monday, index as i64));
            let Some(more) = self.day_more.get(&day).copied().filter(|more| *more > 0) else {
                continue;
            };
            let day_name = day.clone();
            content = content.child(
                div()
                    .id(("week-day-more", index))
                    .absolute()
                    .top(px(bar_height + 1.0))
                    .left(relative(index as f32 / 7.0))
                    .w(relative(1.0 / 7.0))
                    .h(px(MORE_LINE_HEIGHT))
                    .px(px(6.0))
                    .flex()
                    .items_center()
                    .text_meta()
                    .text_color(colors.soft)
                    .cursor_pointer()
                    .hover(move |style| style.text_color(colors.ink))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(WeekEvent::MoreOn {
                            day: day_name.clone(),
                        });
                    }))
                    .child(format!(
                        "{} more",
                        crate::calendar_view::grouped_number(more)
                    )),
            );
        }
        if overflow {
            let hidden = bars
                .iter()
                .filter(|bar| bar.lane >= ALL_DAY_MAX_ROWS - 1)
                .count();
            content = content.child(
                div()
                    .absolute()
                    .top(px(
                        (ALL_DAY_MAX_ROWS - 1) as f32 * (ALL_DAY_BAR_HEIGHT + ALL_DAY_GAP)
                    ))
                    .left(px(6.0))
                    .h(px(ALL_DAY_BAR_HEIGHT))
                    .flex()
                    .items_center()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(format!("{hidden} more")),
            );
        }
        let content = bar_space.frame(point(px(0.0), px(0.0)), content);
        div()
            .relative()
            .flex_none()
            .h(px(height))
            .flex()
            .items_start()
            .border_b_1()
            .border_color(colors.line)
            .pr(px(SCROLLBAR_ROOM))
            .child(
                div()
                    .flex_none()
                    .w(px(GUTTER_WIDTH))
                    .px(px(6.0))
                    .pt(px(3.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child("All day"),
            )
            .child(content)
            .child(track_bounds(self.all_day_bounds.clone()))
    }

    /// The grid of 24 hours across the seven days, with the hours in the gutter.
    fn hours_view(&self, colors: ThemeColors, snap: bool, cx: &mut Context<Self>) -> gpui::Div {
        let height = HOURS as f32 * HOUR_HEIGHT;
        let blocks = timed_blocks(&self.items, self.monday);
        let week_id = cx.entity_id().as_non_zero_u64().get();
        let viewport_height = self
            .hours_bounds
            .borrow()
            .map(|bounds| f32::from(bounds.size.height))
            .unwrap_or(0.0);
        let scroll_top = -f32::from(self.scroll.offset().y);
        let view_top = scroll_top - HOUR_MARGIN;
        let view_bottom = scroll_top + viewport_height + HOUR_MARGIN;
        let visible = |top: f32, bottom: f32| -> bool {
            viewport_height <= 0.0 || (bottom >= view_top && top <= view_bottom)
        };
        let mut gutter = div().relative().flex_none().w(px(GUTTER_WIDTH)).h_full();
        for hour in 1..HOURS as u8 {
            let top = f32::from(hour) * HOUR_HEIGHT + 3.0;
            if !visible(top, top + 16.0) {
                continue;
            }
            gutter = gutter.child(
                div()
                    .absolute()
                    .top(px(top))
                    .right(px(6.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child(hour_words(hour)),
            );
        }
        for hour in 0..HOURS as u8 {
            let top = f32::from(hour) * HOUR_HEIGHT;
            if !visible(top, top + 1.0) {
                continue;
            }
            gutter = gutter.child(
                div()
                    .absolute()
                    .top(px(top))
                    .left_0()
                    .right_0()
                    .h(px(1.0))
                    .bg(colors.line),
            );
        }
        let mut grid = div()
            .relative()
            .flex()
            .h(px(height))
            .w_full()
            .pr(px(SCROLLBAR_ROOM))
            .child(gutter);
        for (index, _) in WEEKDAY_SHORT.iter().enumerate() {
            let day = add_days(self.monday, index as i64);
            let is_today = self.today == Some(day);
            let space = motion::GlideSpace::new();
            let mut column = div()
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .when(is_today, |this| this.bg(colors.pick));
            if index > 0 {
                column = column.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .h_full()
                        .w(px(1.0))
                        .bg(colors.line),
                );
            }
            for hour in 0..HOURS as u8 {
                let top = f32::from(hour) * HOUR_HEIGHT;
                if !visible(top, top + 1.0) {
                    continue;
                }
                column = column.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .left_0()
                        .right_0()
                        .h(px(1.0))
                        .bg(colors.line),
                );
            }
            if self.add_enabled {
                let day_name = day_text(day);
                for slot in 0..HOURS * 2 {
                    let top = slot as f32 * HOUR_HEIGHT / 2.0;
                    if !visible(top, top + HOUR_HEIGHT / 2.0) {
                        continue;
                    }
                    let group = SharedString::from(format!("week-add-{week_id}-{index}-{slot}"));
                    let minute = slot as u16 * 30;
                    let day_for_slot = day_name.clone();
                    column = column.child(
                        div()
                            .id((
                                gpui::ElementId::from(("week-add-slot", index)),
                                slot.to_string(),
                            ))
                            .absolute()
                            .top(px(top))
                            .left_0()
                            .right_0()
                            .h(px(HOUR_HEIGHT / 2.0))
                            .cursor_pointer()
                            .group(group.clone())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(WeekEvent::AddAt {
                                    day: day_for_slot.clone(),
                                    minute: Some(minute),
                                });
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left(px(1.0))
                                    .right(px(1.0))
                                    .bottom_0()
                                    .rounded(px(4.0))
                                    .bg(colors.fill)
                                    .opacity(0.0)
                                    .group_hover(group.clone(), |style| style.opacity(0.55)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover(group, |style| style.opacity(1.0))
                                    .child(
                                        gpui::svg()
                                            .data(icons::PLUS)
                                            .id(format!("week-add-plus-{week_id}-{index}-{slot}"))
                                            .size(px(14.0))
                                            .text_color(colors.soft),
                                    ),
                            ),
                    );
                }
            }
            for block in blocks.iter().filter(|block| block.day_index == index) {
                let item = &self.items[block.index];
                let end = self
                    .stretch_state
                    .as_ref()
                    .filter(|state| state.index == block.index)
                    .map_or(block.end, |state| state.end);
                let top = minute_to_y(block.start);
                let bottom =
                    top + minute_to_y(end.saturating_sub(block.start)).max(MIN_BLOCK_HEIGHT);
                let active = self
                    .move_state
                    .as_ref()
                    .is_some_and(|state| state.drag.index == block.index)
                    || self
                        .stretch_state
                        .as_ref()
                        .is_some_and(|state| state.index == block.index);
                if active || visible(top, bottom) {
                    let frame = timed_block(self, item, block, colors, cx);
                    let key = week_item_key(item);
                    let flight = self.motion.take_flight(key);
                    let content: AnyElement = if flight.is_none()
                        && let Some(generation) = self.motion.entering.get(&key)
                    {
                        motion::Appear::new(
                            (
                                gpui::ElementId::from(("week-block-appear", key)),
                                generation.to_string(),
                            ),
                            frame,
                        )
                        .duration(motion::QUICK)
                        .into_any_element()
                    } else {
                        frame.into_any_element()
                    };
                    let mut glided = space
                        .glide(
                            (
                                gpui::ElementId::from(("week-block-glide", key)),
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
                    column = column.child(glided);
                }
            }
            if let Some(state) = &self.move_state
                && state.drag.timed
                && let Some((day_index, Some(minute))) = state.target
                && day_index == index
            {
                let height = minute_to_y(state.drag.duration).max(MIN_BLOCK_HEIGHT);
                column = column.child(
                    div()
                        .absolute()
                        .top(px(minute_to_y(minute)))
                        .left(px(1.0))
                        .right(px(1.0))
                        .h(px(height))
                        .overflow_hidden()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(colors.edge)
                        .bg(colors.fill)
                        .opacity(0.55)
                        .px(px(6.0))
                        .pt(px(2.0))
                        .text_meta()
                        .text_color(colors.soft_on)
                        .child(time_text(minute)),
                );
            }
            if is_today {
                column = column.child(
                    div()
                        .absolute()
                        .top(px(minute_to_y(self.now_minute)))
                        .left_0()
                        .right_0()
                        .h(px(1.0))
                        .bg(colors.main)
                        .child(
                            div()
                                .absolute()
                                .left(px(0.0))
                                .top(px(-(NOW_DOT - 1.0) / 2.0))
                                .size(px(NOW_DOT))
                                .rounded(px(NOW_DOT / 2.0))
                                .bg(colors.main),
                        ),
                );
            }
            let column = space.frame(self.scroll.offset(), column);
            grid = grid.child(column);
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .id("week-hours")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(grid),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .h_full()
                    .w(px(SCROLLBAR_ROOM))
                    .child(Scrollbar::vertical("week-hours-scrollbar", &self.scroll)),
            )
            .child({
                let hours_bounds = self.hours_bounds.clone();
                let view = cx.entity().downgrade();
                canvas(
                    move |bounds, window, cx| {
                        let changed = {
                            let mut slot = hours_bounds.borrow_mut();
                            if slot.as_ref() != Some(&bounds) {
                                *slot = Some(bounds);
                                true
                            } else {
                                false
                            }
                        };
                        if changed && let Some(view) = view.upgrade() {
                            window.defer(cx, move |_window, cx| {
                                view.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
            })
    }

    /// The heading line: the week in words, and Today with the two arrows.
    fn heading_line(&self, colors: ThemeColors, cx: &mut Context<Self>) -> gpui::Div {
        let today_button = Button::new("week-today", "Today")
            .plain()
            .on_click(cx.listener(|this, _, window, cx| this.go_today_clicked(window, cx)));
        let previous_button = Button::new("week-previous-week", "")
            .plain()
            .icon_only(icons::CHEVRON_LEFT)
            .on_click(cx.listener(|this, _, window, cx| this.turn_week_clicked(-1, window, cx)));
        let next_button = Button::new("week-next-week", "")
            .plain()
            .icon_only(icons::CHEVRON_RIGHT)
            .on_click(cx.listener(|this, _, window, cx| this.turn_week_clicked(1, window, cx)));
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
        div()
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
                    .child(week_words(self.monday)),
            )
            .child(controls)
    }
}

impl Focusable for WeekView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<WeekEvent> for WeekView {}

/// Registers the week's key bindings under the key context `Week`. Call once at start-up.
pub fn bind_week_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", WeekLeft, Some("Week")),
        KeyBinding::new("right", WeekRight, Some("Week")),
        KeyBinding::new("up", WeekUp, Some("Week")),
        KeyBinding::new("down", WeekDown, Some("Week")),
        KeyBinding::new("home", WeekHome, Some("Week")),
        KeyBinding::new("escape", WeekDismiss, Some("Week")),
    ]);
}

impl Render for WeekView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() && (self.move_state.is_some() || self.stretch_state.is_some()) {
            if let (Some(index), Some(from)) = (
                self.move_state.as_ref().map(|state| state.drag.index),
                self.drag_origin,
            ) && let Some(item) = self.items.get(index)
            {
                let key = week_item_key(item);
                self.motion.fly_home(key, from);
            }
            self.move_state = None;
            self.stretch_state = None;
            self.edge_scroll = None;
        }
        {
            let mut scene = self.scene.borrow_mut();
            scene.items.clear();
            scene.previous = None;
            scene.next = None;
            scene.switch = None;
        }
        let colors = cx.theme().colors;
        let snap = self.motion.snap;
        let heading = self.heading_line(colors, cx);
        let heads = self.day_heads(colors);
        let all_day = self.all_day_line(colors, snap, cx);
        let hours = self.hours_view(colors, snap, cx);
        let turns = self.motion.turns;
        let turn_from = self.motion.from;
        self.motion.snap = false;
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(all_day)
            .child(hours);
        let body: AnyElement = if turns == 0 {
            body.into_any_element()
        } else {
            motion::Appear::new(("week-body-appear", turns), body)
                .from(turn_from.unwrap_or(motion::Side::Left))
                .distance(12.0)
                .duration(motion::QUICK)
                .into_any_element()
        };
        let drag_moves = cx.entity().downgrade();
        div()
            .id("week-view")
            .key_context("Week")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_dismiss))
            .on_drop(cx.listener(|this, drag: &MoveDrag, _, cx| this.drop_move(drag, cx)))
            .on_drop(cx.listener(|this, drag: &StretchDrag, _, cx| this.drop_stretch(drag, cx)))
            .on_drag_move::<MoveDrag>(move |event: &gpui::DragMoveEvent<MoveDrag>, _, cx| {
                let pointer = event.event.position;
                drag_moves
                    .update(cx, |this, cx| this.move_pointer(pointer, cx))
                    .ok();
            })
            .on_drag_move::<StretchDrag>({
                let stretch_moves = cx.entity().downgrade();
                move |event: &gpui::DragMoveEvent<StretchDrag>, _, cx| {
                    let pointer = event.event.position;
                    stretch_moves
                        .update(cx, |this, cx| this.stretch_pointer(pointer, cx))
                        .ok();
                }
            })
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(heading)
            .child(heads)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        parse_day(text).expect("a real day")
    }

    #[test]
    fn the_week_arithmetic_holds() {
        assert_eq!(week_words(day("2026-12-21")), "Dec 21 to 27, 2026");
        assert_eq!(week_words(day("2026-11-30")), "Nov 30 to Dec 6, 2026");
        assert_eq!(week_words(day("2026-12-28")), "Dec 28, 2026 to Jan 3, 2027");
        assert_eq!(
            side_by_side(&[(540, 600), (540, 600), (540, 600)]),
            [(0, 3), (1, 3), (2, 3)]
        );
        assert_eq!(
            side_by_side(&[(540, 600), (570, 630), (600, 660)]),
            [(0, 2), (1, 2), (0, 2)]
        );
        assert_eq!(side_by_side(&[(540, 600), (600, 660)]), [(0, 1), (0, 1)]);
        for minute in (0..=1425).step_by(15) {
            assert_eq!(minute_from_y(minute_to_y(minute as u16)), minute as u16);
        }
        assert_eq!(minute_from_y(minute_to_y(540) + PX_PER_MINUTE * 7.4), 540);
        assert_eq!(minute_from_y(minute_to_y(540) + PX_PER_MINUTE * 7.6), 555);
        assert_eq!(minute_from_y(0.0), 0);
        assert_eq!(minute_from_y(10000.0), 1425);
    }
}
