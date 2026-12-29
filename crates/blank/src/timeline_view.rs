//! A list's jobs over time: one row each, a bar from its first day to its last.

use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

use blank_core::{Json, SheetRef};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{
    Button, PickChoice, Scrollbar, Segmented, SegmentedEvent, TextStyles, Tooltip, UI_FONT, icons,
    motion, sizes, ui_font_features,
};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ContentMask, Context, CursorStyle, DispatchPhase, Entity,
    EventEmitter, FocusHandle, Focusable, Font, FontWeight, Hsla, KeyBinding, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels,
    Point, Render, ScrollEvent, ScrollHandle, Subscription, Task, TextRun, Window, actions, canvas,
    div, fill, point, prelude::*, px, size,
};

actions!(
    timeline,
    [
        TimelineUp,
        TimelineDown,
        TimelineLeft,
        TimelineRight,
        TimelineHome,
        TimelineEnter
    ]
);

use crate::days::{Day, MONTH_NAMES, day_from_days, day_text, days_from_civil, parse_day, weekday};
use crate::room::Room;

/// One job of a timeline: its row, its days and the bars that come before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineBar {
    pub row: Option<Json>,       // the row's key; None: this bar cannot be dragged
    pub id: Option<String>,      // what other bars' `after` refer to
    pub name: String,            // the name shown in the name column
    pub detail: String,          // the detail shown after the name, in soft text
    pub start: Option<String>,   // "YYYY-MM-DD"; None: the row has no bar
    pub end: Option<String>,     // "YYYY-MM-DD"; None or before the start: one day
    pub after: Vec<String>,      // ids of the bars this one comes after
    pub opens: Option<SheetRef>, // what a click opens
}

/// What a person did on a timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineEvent {
    Opened(SheetRef), // a bar or a name that opens something was clicked
    Moved {
        row: Json,     // the key of the row behind the bar
        start: String, // the bar's new first day, written YYYY-MM-DD
        end: String,   // the bar's new last day, written YYYY-MM-DD
    },
    Shown {
        first_day: String, // the first day shown, written YYYY-MM-DD
        last_day: String,  // the last day shown, written YYYY-MM-DD
    },
    /// The quiet button under the last row was clicked.
    ShowMore,
    /// A bar's dot was let go on another bar: the later row and the earlier bar's id.
    Linked {
        row: Json,
        after: String,
    },
    /// A marked arrow is to go: the later row and the earlier bar's id.
    Unlinked {
        row: Json,
        after: String,
    },
}

/// The quiet button and count under a timeline's last row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineMore {
    /// What the button says.
    pub label: String,
    /// How many rows are shown of how many.
    pub count: String,
    /// Whether a click does nothing while the next rows are read.
    pub dimmed: bool,
}

/// How wide each day is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scale {
    Days,
    Weeks,
    Months,
}

impl Scale {
    /// How wide one day is drawn.
    fn day_width(self) -> f32 {
        match self {
            Scale::Days => 32.0,
            Scale::Weeks => 12.0,
            Scale::Months => 4.0,
        }
    }
}

/// The part is narrower than this: the name column takes less room.
const NARROW_BELOW: f32 = 1000.0;
/// The name column's width when it has room, and when it is narrow.
const NAME_WIDTH: f32 = 240.0;
const NAME_WIDTH_NARROW: f32 = 180.0;
/// The height of the heading line.
const HEADING_HEIGHT: f32 = 32.0;
const ROW_HEIGHT: f32 = 36.0;
const BAR_HEIGHT: f32 = 20.0;
const BAR_LEAST_WIDTH: f32 = 6.0;
/// The heights of the two lines over the days: months and years, then days.
const LINE_ONE: f32 = 18.0;
const LINE_TWO: f32 = 22.0;
/// The height of both lines over the days.
const HEADER_HEIGHT: f32 = LINE_ONE + LINE_TWO;

/// How far the pointer may move between press and release and still be a click.
const CLICK_SLOP: f32 = 4.0;
/// The link dot's diameter, how far its middle sits past a bar's end, and its ring.
const LINK_DOT: f32 = 8.0;
const LINK_DOT_OFFSET: f32 = 8.0;
const LINK_DOT_RING: f32 = 2.0;
/// How close a click must be to an arrow's line to mark it.
const ARROW_HIT: f32 = 5.0;
/// How close to the days' side a dragged bar moves the view along, and how far each tick.
const EDGE_ZONE: f32 = 48.0;
const EDGE_STEP: f32 = 9.6;

/// The short name of a month, such as `Jan`.
fn short_month(month: u8) -> &'static str {
    &MONTH_NAMES[usize::from(month - 1)][..3]
}

#[derive(Clone, Debug)]
struct Entry {
    bar: TimelineBar,
    start: Option<i64>,
    end: Option<i64>,
}

/// Which way a bar lies outside the days shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArrowSide {
    Left,
    Right,
}

/// What a drag does to a bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragMode {
    Move,
    StretchStart,
    StretchEnd,
}

/// A bar drag in progress.
struct DragState {
    row: usize,
    mode: DragMode,
    press: Point<Pixels>,
    pointer: Point<Pixels>,
    press_left_day: f64,
    original_start: i64,
    original_end: i64,
    start: i64,
    end: i64,
    moved: bool,
    press_on_bar: bool,
    bounds: Bounds<Pixels>,
    days_left: Pixels,
    day_width: f32,
    edge_grab: f32,
}

/// A link drag in progress, from a bar's dot.
struct LinkDrag {
    from: usize,
    press: Point<Pixels>,
    pointer: Point<Pixels>,
    moved: bool,
    bounds: Bounds<Pixels>,
}

fn entry_from(bar: TimelineBar) -> Entry {
    let start = bar
        .start
        .as_deref()
        .and_then(parse_day)
        .map(days_from_civil);
    let end = match (
        start,
        bar.end.as_deref().and_then(parse_day).map(days_from_civil),
    ) {
        (Some(first), Some(last)) if last >= first => Some(last),
        (Some(first), _) => Some(first),
        _ => None,
    };
    Entry { bar, start, end }
}

/// The widths the part is laid out with.
#[derive(Clone, Copy)]
struct Metrics {
    /// How wide the name column is.
    name_width: f32,
    /// How wide the days are.
    days_width: f32,
}

impl Metrics {
    /// The widths of a part `width` px wide.
    fn new(width: f32) -> Self {
        let name_width = if width < NARROW_BELOW {
            NAME_WIDTH_NARROW
        } else {
            NAME_WIDTH
        };
        Self {
            name_width,
            days_width: (width - name_width).max(1.0),
        }
    }
}

/// How far a scroll event moves the view sideways, if it does: its sideways part, or the
/// wheel's part with Shift held.
fn sideways_delta(delta: Point<Pixels>, shift: bool) -> Option<Pixels> {
    if shift {
        if delta.x != px(0.0) {
            Some(delta.x)
        } else if delta.y != px(0.0) {
            Some(delta.y)
        } else {
            None
        }
    } else if delta.x != px(0.0) {
        Some(delta.x)
    } else {
        None
    }
}

/// The width of `text` in the small soft type over the days.
fn meta_text_width(window: &Window, text: &str) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: Font {
            family: UI_FONT.into(),
            features: ui_font_features(),
            ..Default::default()
        },
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        window
            .text_system()
            .layout_line(text, px(12.0), &[run], None)
            .width,
    )
}

/// A day as the drag box writes it: the short month name and the day's number.
fn short_day(day: i64) -> String {
    let day = day_from_days(day);
    format!("{} {}", short_month(day.month), day.day)
}

/// The words in the box above a dragged bar: `Jan 5 to Jan 9`, or `Jan 5` for one day.
fn drag_box_text(start: i64, end: i64) -> String {
    let first = short_day(start);
    if start == end {
        first
    } else {
        format!("{first} to {}", short_day(end))
    }
}

/// The day a pixel `x` px from the left edge of the days falls on.
fn day_at_pixel(x: f32, left: f64, day_width: f32) -> i64 {
    (left + f64::from(x) / f64::from(day_width)).floor() as i64
}

/// The left edge of `day` in pixels from the left edge of the days.
fn pixel_of_day(day: i64, left: f64, day_width: f32) -> f32 {
    ((day as f64 - left) * f64::from(day_width)) as f32
}

/// A start stretched to `wanted`, never past the bar's last day.
fn stretch_start_day(wanted: i64, end: i64) -> i64 {
    wanted.min(end)
}

/// An end stretched to `wanted`, never before the bar's first day.
fn stretch_end_day(wanted: i64, start: i64) -> i64 {
    wanted.max(start)
}

/// A bar's left edge and width in the days, from its first to its last day.
fn bar_rect(start: i64, end: i64, left: f64, day_width: f32) -> (f32, f32) {
    let x = pixel_of_day(start, left, day_width);
    let natural = ((end - start + 1) as f64 * f64::from(day_width)) as f32;
    (x, natural.max(BAR_LEAST_WIDTH))
}

/// One row under the last bar: a quiet button across the name column and its count.
fn render_more(
    more: TimelineMore,
    metrics: Metrics,
    colors: ThemeColors,
    cx: &mut Context<TimelineView>,
) -> AnyElement {
    let loading = more.dimmed;
    let mut button = div()
        .id("timeline-more")
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .h(px(sizes::CONTROL_HEIGHT))
        .px(px(12.0))
        .rounded(px(sizes::CORNER_CONTROL))
        .text_button()
        .text_color(if loading { colors.off } else { colors.ink })
        .child(more.label);
    if !loading {
        button = button
            .cursor_pointer()
            .hover(move |style| style.bg(colors.fill))
            .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
                cx.emit(TimelineEvent::ShowMore);
            }));
    }
    div()
        .flex_none()
        .flex()
        .items_center()
        .w_full()
        .h(px(ROW_HEIGHT))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .w(px(metrics.name_width))
                .px(px(6.0))
                .child(button),
        )
        .child(
            div()
                .pl(px(12.0))
                .text_meta()
                .text_color(colors.soft)
                .child(more.count),
        )
        .into_any_element()
}

/// The arrow marked for deleting: the earlier bar's id and the later row's key.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MarkedArrow {
    earlier_id: String,
    later_row: Json,
}

/// One bar as the arrows between bars need it: its row, days, id and the bars before it.
struct ArrowBar {
    row: usize,
    start: i64,
    end: i64,
    id: Option<String>,
    after: Vec<String>,
    key: Option<Json>,
}

/// Whether the bar at `to` may take a link from the bar at `from`: it cannot be itself,
/// one it already comes after, or one that already comes after it through a chain.
fn can_take_arrow(entries: &[Entry], from: usize, to: usize) -> bool {
    if from == to {
        return false;
    }
    let (Some(source), Some(target)) = (entries.get(from), entries.get(to)) else {
        return false;
    };
    if source.bar.row.is_none()
        || target.bar.row.is_none()
        || source.start.is_none()
        || target.start.is_none()
    {
        return false;
    }
    let (Some(source_id), Some(target_id)) = (source.bar.id.as_deref(), target.bar.id.as_deref())
    else {
        return false;
    };
    if target.bar.after.iter().any(|id| id == source_id) {
        return false;
    }
    let mut by_id: HashMap<&str, &Entry> = HashMap::new();
    for entry in entries {
        if let Some(id) = entry.bar.id.as_deref() {
            by_id.entry(id).or_insert(entry);
        }
    }
    let mut seen: HashMap<&str, ()> = HashMap::new();
    let mut stack: Vec<&str> = source.bar.after.iter().map(String::as_str).collect();
    while let Some(id) = stack.pop() {
        if id == target_id {
            return false;
        }
        if seen.insert(id, ()).is_some() {
            continue;
        }
        if let Some(entry) = by_id.get(id) {
            stack.extend(entry.bar.after.iter().map(String::as_str));
        }
    }
    true
}

/// Paints a horizontal or vertical line from one point to another.
fn paint_line(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Hsla,
    width: f32,
) {
    let half = px(width * 0.5);
    if from.y == to.y {
        let left = from.x.min(to.x);
        let right = from.x.max(to.x);
        paint_rect(window, left, from.y - half, right, from.y + half, color);
    } else {
        let top = from.y.min(to.y);
        let bottom = from.y.max(to.y);
        paint_rect(window, from.x - half, top, from.x + half, bottom, color);
    }
}

/// Paints a line of `width` px between two points at any angle.
fn paint_slanted_line(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    color: Hsla,
    width: f32,
) {
    let dx = f32::from(to.x - from.x);
    let dy = f32::from(to.y - from.y);
    let length = (dx * dx + dy * dy).sqrt();
    if length <= 0.0 {
        return;
    }
    let half = width * 0.5;
    let ox = px(-dy / length * half);
    let oy = px(dx / length * half);
    let mut builder = PathBuilder::fill();
    builder.add_polygon(
        &[
            point(from.x + ox, from.y + oy),
            point(to.x + ox, to.y + oy),
            point(to.x - ox, to.y - oy),
            point(from.x - ox, from.y - oy),
        ],
        true,
    );
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// Paints a small arrowhead with its tip at `tip`, pointing right.
fn paint_arrowhead(window: &mut Window, tip: Point<Pixels>, color: Hsla) {
    let mut builder = PathBuilder::fill();
    builder.add_polygon(
        &[
            tip,
            point(tip.x - px(4.0), tip.y - px(3.0)),
            point(tip.x - px(4.0), tip.y + px(3.0)),
        ],
        true,
    );
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// The line an arrow takes from one bar to another, and its tip.
struct ArrowShape {
    later: usize,
    earlier_id: String,
    late: bool,
    segments: Vec<(Point<Pixels>, Point<Pixels>)>,
    tip: Point<Pixels>,
}

/// Works out the lines from each bar to the bars that come after it.
fn arrow_shapes(
    bounds: Bounds<Pixels>,
    metrics: Metrics,
    left: f64,
    day_width: f32,
    scroll_y: f32,
    bars: &[ArrowBar],
) -> Vec<ArrowShape> {
    let days_left = bounds.left() + px(metrics.name_width);
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (index, bar) in bars.iter().enumerate() {
        if let Some(id) = bar.id.as_deref() {
            by_id.entry(id).or_insert(index);
        }
    }
    let center_y =
        |row: usize| bounds.top() + px(row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5 + scroll_y);
    let mut shapes = Vec::new();
    for (later_index, later) in bars.iter().enumerate() {
        for id in &later.after {
            let Some(earlier_index) = by_id.get(id.as_str()).copied() else {
                continue;
            };
            if earlier_index == later_index {
                continue;
            }
            let earlier = &bars[earlier_index];
            let (ax, aw) = bar_rect(earlier.start, earlier.end, left, day_width);
            let a_right = days_left + px(ax + aw);
            let (bx, _) = bar_rect(later.start, later.end, left, day_width);
            let b_left = days_left + px(bx);
            let ya = center_y(earlier.row);
            let yb = center_y(later.row);
            let x1 = a_right + px(8.0);
            let mut segments = vec![(point(a_right, ya), point(x1, ya))];
            if b_left > x1 {
                segments.push((point(x1, ya), point(x1, yb)));
                segments.push((point(x1, yb), point(b_left, yb)));
            } else {
                let channel = if later.row >= earlier.row {
                    bounds.top() + px((earlier.row + 1) as f32 * ROW_HEIGHT + scroll_y)
                } else {
                    bounds.top() + px(earlier.row as f32 * ROW_HEIGHT + scroll_y)
                };
                let x2 = b_left - px(8.0);
                segments.push((point(x1, ya), point(x1, channel)));
                segments.push((point(x1, channel), point(x2, channel)));
                segments.push((point(x2, channel), point(x2, yb)));
                segments.push((point(x2, yb), point(b_left, yb)));
            }
            shapes.push(ArrowShape {
                later: later_index,
                earlier_id: id.clone(),
                late: later.start <= earlier.end,
                segments,
                tip: point(b_left, yb),
            });
        }
    }
    shapes
}

/// Draws the arrows from each bar to the bars that come after it, over the grid.
#[allow(clippy::too_many_arguments)]
fn paint_dependencies(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    metrics: Metrics,
    left: f64,
    day_width: f32,
    scroll_y: f32,
    bars: &[ArrowBar],
    marked: Option<&MarkedArrow>,
    colors: ThemeColors,
) {
    let days_left = bounds.left() + px(metrics.name_width);
    let days = Bounds::new(
        point(days_left, bounds.top()),
        size(px(metrics.days_width), bounds.size.height),
    );
    let shapes = arrow_shapes(bounds, metrics, left, day_width, scroll_y, bars);
    window.with_content_mask(Some(ContentMask { bounds: days }), |window| {
        for shape in &shapes {
            let is_marked = marked.is_some_and(|mark| {
                mark.earlier_id == shape.earlier_id
                    && bars.get(shape.later).and_then(|bar| bar.key.as_ref())
                        == Some(&mark.later_row)
            });
            let color = if is_marked {
                colors.main
            } else if shape.late {
                colors.bad
            } else {
                colors.off_ink
            };
            let width = if is_marked { 2.0 } else { 1.0 };
            for &(from, to) in &shape.segments {
                paint_line(window, from, to, color, width);
            }
            paint_arrowhead(window, shape.tip, color);
        }
    });
}

/// How far a point is from a line segment.
fn point_segment_distance(p: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>) -> f32 {
    let px = f32::from(p.x - a.x);
    let py = f32::from(p.y - a.y);
    let bx = f32::from(b.x - a.x);
    let by = f32::from(b.y - a.y);
    let length = bx * bx + by * by;
    let t = if length > 0.0 {
        ((px * bx + py * by) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = px - bx * t;
    let dy = py - by * t;
    (dx * dx + dy * dy).sqrt()
}

/// Paints a solid rectangle between two corners, when it has room.
fn paint_rect(
    window: &mut Window,
    left: Pixels,
    top: Pixels,
    right: Pixels,
    bottom: Pixels,
    color: Hsla,
) {
    if right <= left || bottom <= top {
        return;
    }
    window.paint_quad(fill(
        Bounds::new(point(left, top), size(right - left, bottom - top)),
        color,
    ));
}

/// Paints the day grid in the body of the timeline: weekend wash, day lines and today.
#[allow(clippy::too_many_arguments)]
fn paint_grid(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    metrics: Metrics,
    scale: Scale,
    today: Option<i64>,
    left: f64,
    hovered_row: Option<usize>,
    selected_row: Option<usize>,
    rows_scroll: ScrollHandle,
    colors: ThemeColors,
) {
    let dw = scale.day_width();
    let shown = f64::from(metrics.days_width) / f64::from(dw);
    let first = left.floor() as i64;
    let last = (left + shown - 1e-4).floor() as i64;
    let days_left = bounds.left() + px(metrics.name_width);
    let days = Bounds::new(
        point(days_left, bounds.top()),
        size(px(metrics.days_width), bounds.size.height),
    );
    window.with_content_mask(Some(ContentMask { bounds: days }), |window| {
        if scale == Scale::Days {
            for number in first..=last {
                if weekday(day_from_days(number)) < 5 {
                    continue;
                }
                let x = days_left + px(((number as f64 - left) * f64::from(dw)) as f32);
                paint_rect(
                    window,
                    x,
                    bounds.top(),
                    x + px(dw),
                    bounds.bottom(),
                    colors.shut,
                );
            }
        }
        for (slot, row) in [hovered_row, selected_row].into_iter().enumerate() {
            if let Some(row) = row
                && (slot == 0 || selected_row != hovered_row)
            {
                let y = f32::from(rows_scroll.offset().y) + row as f32 * ROW_HEIGHT;
                let top = (bounds.top() + px(y)).max(bounds.top());
                let bottom = (bounds.top() + px(y + ROW_HEIGHT)).min(bounds.bottom());
                let right = days_left + px(metrics.days_width);
                paint_rect(window, days_left, top, right, bottom, colors.hover);
            }
        }
        match scale {
            Scale::Days | Scale::Weeks => {
                for number in first..=last {
                    let day = day_from_days(number);
                    let x = ((number as f64 - left) * f64::from(dw)) as f32;
                    if x < 0.0 || x >= metrics.days_width {
                        continue;
                    }
                    let line = match scale {
                        Scale::Days => true,
                        Scale::Weeks => weekday(day) == 0 || day.day == 1,
                        Scale::Months => false,
                    };
                    if line {
                        let color = if day.day == 1 {
                            colors.edge
                        } else {
                            colors.line
                        };
                        let x = days_left + px(x);
                        paint_rect(window, x, bounds.top(), x + px(1.0), bounds.bottom(), color);
                    }
                }
            }
            Scale::Months => {
                let first_day = day_from_days(first);
                let mut anchor = days_from_civil(Day {
                    year: first_day.year,
                    month: first_day.month,
                    day: 1,
                });
                while anchor <= last {
                    let x = ((anchor as f64 - left) * f64::from(dw)) as f32;
                    if x >= 0.0 && x < metrics.days_width {
                        let x = days_left + px(x);
                        paint_rect(
                            window,
                            x,
                            bounds.top(),
                            x + px(1.0),
                            bounds.bottom(),
                            colors.line,
                        );
                    }
                    let day = day_from_days(anchor);
                    anchor = if day.month == 12 {
                        days_from_civil(Day {
                            year: day.year + 1,
                            month: 1,
                            day: 1,
                        })
                    } else {
                        days_from_civil(Day {
                            year: day.year,
                            month: day.month + 1,
                            day: 1,
                        })
                    };
                }
            }
        }
        if let Some(today) = today {
            let x = ((today as f64 - left + 0.5) * f64::from(dw) - 0.5) as f32;
            if x + 1.0 > 0.0 && x < metrics.days_width {
                let x = days_left + px(x);
                paint_rect(
                    window,
                    x,
                    bounds.top(),
                    x + px(1.0),
                    bounds.bottom(),
                    colors.main,
                );
            }
        }
    });
}

/// A timeline block drawn as rows of bars under a heading of days.
pub struct TimelineView {
    /// Today's day as days from 1 January 1970.
    today: Option<i64>,
    /// The bars shown, in the order of their rows.
    entries: Vec<Entry>,
    /// The row the keys are on, if any.
    selected: Option<usize>,
    /// The row a key move or a picture asked to bring into view this frame.
    reveal: Option<usize>,
    /// The keyboard's handle on the timeline.
    focus_handle: FocusHandle,
    /// Whether bars with a row may be dragged, stretched at the start, or at the end.
    move_enabled: bool,
    start_stretch_enabled: bool,
    end_stretch_enabled: bool,
    /// Whether bars may be linked by hand and arrows marked.
    link_enabled: bool,
    /// Where the rows are scrolled to upwards and downwards.
    rows_scroll: ScrollHandle,
    /// The row under the pointer and the bar under it, if any.
    hovered_row: Option<usize>,
    hovered_bar: Option<usize>,
    /// The body's bounds on the window, last drawn.
    body_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The row pressed on, and where, until the button is let go.
    pressed_row: Option<(usize, Point<Pixels>)>,
    /// The edge arrow pressed, until the button is let go.
    pressed_arrow: Option<(usize, ArrowSide, Point<Pixels>)>,
    /// The bar being dragged, if one is.
    drag: Option<DragState>,
    /// The link being dragged from a bar's dot, if one is.
    link_drag: Option<LinkDrag>,
    /// The bar under the pointer that may take the dragged link.
    link_target: Option<usize>,
    /// The arrow marked for deleting, if one is.
    marked: Option<MarkedArrow>,
    /// Keeps the view following a dragged bar at its side.
    edge_scroll: Option<Task<()>>,
    /// The cursor the part asks for at the pointer.
    cursor: CursorStyle,
    /// The words that head the name column.
    name_heading: String,
    /// The days' width.
    scale: Scale,
    /// The day at the left edge of the days, as a fractional day number.
    left_day: f64,
    /// Whether the view still sits where it opened, before any turn or move.
    opening: bool,
    /// The part's width and height, last measured.
    measured: Option<(f32, f32)>,
    /// The room the timeline itself has on screen.
    room: Room,
    /// The size last sent to be kept.
    size_state: Rc<Cell<Option<(f32, f32)>>>,
    /// The days shown, last told to the owner.
    shown: Option<(i64, i64)>,
    /// The button and count under the last row, when there are rows to show.
    more: Option<TimelineMore>,
    /// The `Days`, `Weeks`, `Months` switch.
    segmented: Entity<Segmented>,
    /// Keeps the switch's picked events connected.
    _segmented_events: Subscription,
    /// Turns made by clicking, each with the side the days come from.
    turn_serial: u64,
    turn_from: Option<motion::Side>,
}

impl TimelineView {
    /// Makes a timeline for `today`, written `YYYY-MM-DD`, with `name_heading` over the
    /// names. It opens on `Weeks`.
    pub fn new(today: &str, name_heading: &str, cx: &mut Context<Self>) -> Self {
        let segmented = cx.new(|cx| {
            Segmented::new(cx)
                .with_choices(vec![
                    PickChoice::new("days", "Days"),
                    PickChoice::new("weeks", "Weeks"),
                    PickChoice::new("months", "Months"),
                ])
                .with_chosen("weeks")
        });
        let events = cx.subscribe(
            &segmented,
            |this: &mut Self, _, event: &SegmentedEvent, cx| {
                let SegmentedEvent::Picked(key) = event;
                this.pick_scale(key.as_ref(), cx);
            },
        );
        Self {
            today: parse_day(today).map(days_from_civil),
            entries: Vec::new(),
            selected: None,
            reveal: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            move_enabled: false,
            start_stretch_enabled: false,
            end_stretch_enabled: false,
            link_enabled: false,
            rows_scroll: ScrollHandle::new(),
            hovered_row: None,
            hovered_bar: None,
            body_bounds: Rc::new(Cell::new(None)),
            pressed_row: None,
            pressed_arrow: None,
            drag: None,
            link_drag: None,
            link_target: None,
            marked: None,
            edge_scroll: None,
            cursor: CursorStyle::Arrow,
            name_heading: name_heading.to_string(),
            scale: Scale::Weeks,
            left_day: 0.0,
            opening: true,
            measured: None,
            room: Room::new(),
            size_state: Rc::new(Cell::new(None)),
            shown: None,
            more: None,
            segmented,
            _segmented_events: events,
            turn_serial: 0,
            turn_from: None,
        }
    }

    /// Where to press and let go to move `row` by `shift_days`, or stretch its end, for the
    /// walk-through.
    pub fn drag_points_for_scene(
        &self,
        row: usize,
        shift_days: i32,
        stretch_end: bool,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let bounds = self.body_bounds.get()?;
        let entry = self.entries.get(row)?;
        let start = entry.start?;
        let end = entry.end?;
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let left = self.shown_left(&metrics);
        let day_width = self.scale.day_width();
        let (x, width) = bar_rect(start, end, left, day_width);
        let days_left = bounds.left() + px(metrics.name_width);
        let y = bounds.top()
            + self.rows_scroll.offset().y
            + px(row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5);
        let press_x = if stretch_end {
            days_left + px(x + width - 1.0)
        } else {
            days_left + px(x + width * 0.5)
        };
        let press = point(press_x, y);
        let release = point(press_x + px(shift_days as f32 * day_width), y);
        Some((press, release))
    }

    /// Where to press and let go to draw a link from `from`'s dot to `to`'s bar, for the
    /// walk-through.
    pub fn link_points_for_scene(
        &self,
        from: usize,
        to: usize,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        if !self.link_enabled {
            return None;
        }
        let bounds = self.body_bounds.get()?;
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let left = self.shown_left(&metrics);
        let press = self.link_dot_center(bounds, from, &metrics, left)?;
        let (start, end) = self.effective_days(to)?;
        let (x, width) = bar_rect(start, end, left, self.scale.day_width());
        let days_left = bounds.left() + px(metrics.name_width);
        let release = point(
            days_left + px(x + width * 0.5),
            bounds.top()
                + self.rows_scroll.offset().y
                + px(to as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5),
        );
        let days_right = days_left + px(metrics.days_width);
        let in_days =
            |p: Point<Pixels>| p.x >= days_left && p.x <= days_right && bounds.contains(&p);
        (in_days(press) && in_days(release)).then_some((press, release))
    }

    /// Whether the bar at `to` may take a link from the bar at `from`, for scenes.
    pub fn can_link_for_scene(&self, from: usize, to: usize) -> bool {
        self.link_enabled && can_take_arrow(&self.entries, from, to)
    }

    /// A point on the line of the arrow from `earlier_id` to the bar at `later`, for
    /// clicking it in a scene.
    pub fn arrow_click_point_for_scene(
        &self,
        later: usize,
        earlier_id: &str,
    ) -> Option<Point<Pixels>> {
        if !self.link_enabled {
            return None;
        }
        let bounds = self.body_bounds.get()?;
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let left = self.shown_left(&metrics);
        let scroll_y = f32::from(self.rows_scroll.offset().y);
        let bars = self.arrow_bars();
        let shapes = arrow_shapes(
            bounds,
            metrics,
            left,
            self.scale.day_width(),
            scroll_y,
            &bars,
        );
        let days_left = bounds.left() + px(metrics.name_width);
        let days_right = days_left + px(metrics.days_width);
        for shape in shapes {
            if shape.earlier_id != earlier_id
                || bars.get(shape.later).map(|bar| bar.row) != Some(later)
            {
                continue;
            }
            for (from, to) in shape.segments {
                for step in [0.5_f32, 0.25, 0.75, 0.125, 0.375, 0.625, 0.875] {
                    let p = point(
                        from.x + (to.x - from.x) * step,
                        from.y + (to.y - from.y) * step,
                    );
                    if p.x < days_left || p.x > days_right || !bounds.contains(&p) {
                        continue;
                    }
                    if self.click_marks_arrow(bounds, p, &metrics) {
                        return Some(p);
                    }
                }
            }
        }
        None
    }

    /// Whether a press at `position` would mark the arrow under it rather than start
    /// a bar drag, stretch or open.
    fn click_marks_arrow(
        &self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        metrics: &Metrics,
    ) -> bool {
        let Some(row) = self.row_at(bounds, position) else {
            return false;
        };
        let x = f32::from(position.x - bounds.left());
        if x < metrics.name_width {
            return false;
        }
        let x_days = x - metrics.name_width;
        let y_row = f32::from(position.y - bounds.top() - self.rows_scroll.offset().y)
            - row as f32 * ROW_HEIGHT;
        let left = self.shown_left(metrics);
        if self.link_dot_hit(bounds, row, metrics, left, position)
            || self.arrow_hit(row, metrics, left, x_days, y_row).is_some()
            || self.drag_zone(row, left, x_days, y_row).is_some()
            || self.bar_hit(row, left, x_days, y_row).is_some()
        {
            return false;
        }
        self.arrow_mark_at(bounds, position, metrics).is_some()
    }

    /// Scrolls the rows down to a row, for a picture.
    pub fn scroll_rows_for_scene(&mut self, row: usize, cx: &mut Context<Self>) {
        self.reveal = Some(row);
        self.rows_scroll.scroll_to_top_of_item(row);
        cx.notify();
    }

    /// Puts a quiet button and count under the last row, or takes them away.
    pub fn set_more(&mut self, more: Option<TimelineMore>, cx: &mut Context<Self>) {
        if self.more != more {
            self.more = more;
            cx.notify();
        }
    }

    /// Shows `bars` in the order of their rows.
    pub fn show(&mut self, bars: &[TimelineBar], cx: &mut Context<Self>) {
        self.entries = bars.iter().cloned().map(entry_from).collect();
        self.selected = self.selected.filter(|index| *index < self.entries.len());
        let marked = self.marked.take();
        self.marked = marked.filter(|mark| self.marked_arrow_exists(mark));
        if self.opening
            && let Some((width, _)) = self.measured
        {
            self.left_day = self.opening_left(&Metrics::new(width));
        }
        self.announce_shown(cx);
        cx.notify();
    }

    /// Gives the view new bars without moving the days or scale shown.
    pub fn set_bars(&mut self, bars: &[TimelineBar], cx: &mut Context<Self>) {
        if self.opening
            && let Some((width, _)) = self.measured
        {
            self.left_day = self.opening_left(&Metrics::new(width));
            self.opening = false;
        }
        self.entries = bars.iter().cloned().map(entry_from).collect();
        self.selected = self.selected.filter(|index| *index < self.entries.len());
        self.hovered_row = self.hovered_row.filter(|index| *index < self.entries.len());
        self.hovered_bar = self.hovered_bar.filter(|index| *index < self.entries.len());
        let marked = self.marked.take();
        self.marked = marked.filter(|mark| self.marked_arrow_exists(mark));
        self.link_target = None;
        self.announce_shown(cx);
        cx.notify();
    }

    /// Opens the timeline with `day`, written `YYYY-MM-DD`, at the left edge, for a
    /// picture.
    pub fn open_at_day(&mut self, day: &str, cx: &mut Context<Self>) {
        let Some(day) = parse_day(day) else {
            return;
        };
        self.opening = false;
        self.left_day = days_from_civil(day) as f64;
        self.announce_shown(cx);
        cx.notify();
    }

    /// The first and last days shown, as `YYYY-MM-DD`, once the part has been measured.
    pub fn shown_span(&self) -> Option<(String, String)> {
        let (first, last) = self.current_shown()?;
        Some((
            day_text(day_from_days(first)),
            day_text(day_from_days(last)),
        ))
    }

    /// The first and last days shown, as day numbers, once the part has been measured.
    fn current_shown(&self) -> Option<(i64, i64)> {
        let (width, _) = self.measured?;
        let metrics = Metrics::new(width);
        Some(self.shown_days(&metrics, self.shown_left(&metrics)))
    }

    /// Tells the owner when the days shown have changed.
    fn announce_shown(&mut self, cx: &mut Context<Self>) {
        let Some((first, last)) = self.current_shown() else {
            return;
        };
        if self.shown != Some((first, last)) {
            self.shown = Some((first, last));
            cx.emit(TimelineEvent::Shown {
                first_day: day_text(day_from_days(first)),
                last_day: day_text(day_from_days(last)),
            });
        }
    }

    /// Turns dragging a bar to another day on or off.
    pub fn set_move_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.move_enabled != enabled {
            self.move_enabled = enabled;
            cx.notify();
        }
    }

    /// Turns stretching a bar's first day on or off.
    pub fn set_start_stretch_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.start_stretch_enabled != enabled {
            self.start_stretch_enabled = enabled;
            cx.notify();
        }
    }

    /// Turns stretching a bar's last day on or off.
    pub fn set_end_stretch_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.end_stretch_enabled != enabled {
            self.end_stretch_enabled = enabled;
            cx.notify();
        }
    }

    /// Turns linking bars by hand on or off.
    pub fn set_link_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.link_enabled != enabled {
            self.link_enabled = enabled;
            if !enabled {
                self.link_drag = None;
                self.link_target = None;
                self.marked = None;
                self.edge_scroll = None;
            }
            cx.notify();
        }
    }

    /// Changes the scale from the switch, keeping the day at the left edge.
    fn pick_scale(&mut self, key: &str, cx: &mut Context<Self>) {
        let scale = match key {
            "days" => Scale::Days,
            "weeks" => Scale::Weeks,
            "months" => Scale::Months,
            _ => return,
        };
        if self.scale != scale {
            self.opening = false;
            self.scale = scale;
            self.announce_shown(cx);
            cx.notify();
        }
    }

    /// Shows the part at `scale`, `days`, `weeks` or `months`, for a picture. Before the
    /// part is measured it opens at that scale; after, it keeps the day at the left edge.
    pub fn show_scale(&mut self, scale: &str, cx: &mut Context<Self>) {
        let next = match scale {
            "days" => Scale::Days,
            "weeks" => Scale::Weeks,
            "months" => Scale::Months,
            _ => return,
        };
        if self.measured.is_some() {
            self.opening = false;
        }
        self.scale = next;
        self.segmented.update(cx, |segmented, cx| {
            segmented.set_chosen(Some(scale.to_string().into()), cx);
        });
        self.announce_shown(cx);
        cx.notify();
    }

    /// The widths of the part, measured when it has been.
    fn metrics(&self, window: &Window) -> Metrics {
        let width = self
            .measured
            .map(|(width, _)| width)
            .unwrap_or_else(|| self.room.width(window));
        Metrics::new(width)
    }

    /// Keeps the measured size and puts the view in its opening place the first time.
    fn layout_measured(&mut self, width: f32, height: f32, cx: &mut Context<Self>) {
        if self.measured.is_some_and(|(old_w, old_h)| {
            (old_w - width).abs() < 0.01 && (old_h - height).abs() < 0.01
        }) {
            return;
        }
        self.measured = Some((width, height));
        if self.opening {
            self.left_day = self.opening_left(&Metrics::new(width));
        }
        self.announce_shown(cx);
        cx.notify();
    }

    /// The day at the left edge.
    fn shown_left(&self, metrics: &Metrics) -> f64 {
        if self.opening {
            self.opening_left(metrics)
        } else {
            self.left_day
        }
    }

    /// The opening left edge: today one fifth from the left, unless no bar touches the
    /// days shown then, when the bar whose start is nearest today is one fifth from the
    /// left instead.
    fn opening_left(&self, metrics: &Metrics) -> f64 {
        let Some(today) = self.today else {
            return 0.0;
        };
        let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
        let left = today as f64 - 0.2 * shown;
        let first = left.floor() as i64;
        let last = (left + shown - 1e-4).floor() as i64;
        let touching = self.entries.iter().any(|entry| {
            matches!(
                (entry.start, entry.end),
                (Some(start), Some(end)) if start <= last && end >= first
            )
        });
        if touching {
            return left;
        }
        let nearest = self
            .entries
            .iter()
            .filter_map(|entry| entry.start)
            .min_by_key(|start| (*start - today).abs());
        nearest.map_or(left, |start| start as f64 - 0.2 * shown)
    }

    /// The first and last days shown, as day numbers.
    fn shown_days(&self, metrics: &Metrics, left: f64) -> (i64, i64) {
        let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
        (left.floor() as i64, (left + shown - 1e-4).floor() as i64)
    }

    /// The days shown, in words: `December 2026` in one month, else `Dec 2026 to Feb 2027`.
    fn shown_title(&self, metrics: &Metrics, left: f64) -> String {
        let (first, last) = self.shown_days(metrics, left);
        let first = day_from_days(first);
        let last = day_from_days(last);
        if (first.year, first.month) == (last.year, last.month) {
            format!(
                "{} {}",
                MONTH_NAMES[usize::from(first.month - 1)],
                first.year
            )
        } else {
            format!(
                "{} {} to {} {}",
                short_month(first.month),
                first.year,
                short_month(last.month),
                last.year
            )
        }
    }

    /// The month and year (or year, on `Months`) where each period starts: text and left
    /// x in the days. The one running at the left edge stays whole there until the next
    /// one leaves it no room, and none is drawn unless it fits whole.
    fn period_labels(&self, window: &Window, metrics: &Metrics, left: f64) -> Vec<(String, f32)> {
        let dw = self.scale.day_width();
        let first = day_from_days(left.floor() as i64);
        let yearly = self.scale == Scale::Months;
        let mut anchor = days_from_civil(Day {
            year: first.year,
            month: if yearly { 1 } else { first.month },
            day: 1,
        });
        let mut raw = Vec::new();
        loop {
            let x = ((anchor as f64 - left) * f64::from(dw)) as f32;
            if x >= metrics.days_width {
                break;
            }
            let day = day_from_days(anchor);
            let text = if yearly {
                day.year.to_string()
            } else {
                format!("{} {}", MONTH_NAMES[usize::from(day.month - 1)], day.year)
            };
            let width = meta_text_width(window, &text);
            raw.push((text, x, width));
            anchor = if yearly || day.month == 12 {
                days_from_civil(Day {
                    year: day.year + 1,
                    month: 1,
                    day: 1,
                })
            } else {
                days_from_civil(Day {
                    year: day.year,
                    month: day.month + 1,
                    day: 1,
                })
            };
        }
        let mut labels = Vec::new();
        for (index, (text, x, width)) in raw.iter().enumerate() {
            let next = raw
                .get(index + 1)
                .map_or(metrics.days_width, |(_, next_x, _)| *next_x);
            let (start, limit) = if *x < 0.0 {
                (0.0, next)
            } else {
                (*x, next.min(metrics.days_width))
            };
            if *width <= limit - start && limit > start {
                labels.push((text.clone(), start));
            }
        }
        labels
    }

    /// One number in the second line over the days, marked as today when it is today's.
    fn day_label(
        &self,
        day_number: i64,
        text: String,
        left: f32,
        width: f32,
        colors: ThemeColors,
    ) -> AnyElement {
        let marked = self.today == Some(day_number);
        let number: AnyElement = if marked {
            div()
                .h(px(17.0))
                .px(px(5.0))
                .rounded(px(4.0))
                .bg(colors.now)
                .text_color(colors.on)
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .items_center()
                .text_meta()
                .child(text)
                .into_any_element()
        } else {
            div()
                .text_meta()
                .text_color(colors.soft)
                .child(text)
                .into_any_element()
        };
        div()
            .absolute()
            .left(px(left))
            .top_0()
            .h(px(LINE_TWO))
            .w(px(width))
            .flex()
            .items_center()
            .justify_center()
            .child(number)
            .into_any_element()
    }

    /// Turns the view by `direction` times three quarters of what is shown.
    fn turn(&mut self, direction: f64, window: &Window, cx: &mut Context<Self>) {
        let metrics = self.metrics(window);
        let left = self.shown_left(&metrics);
        let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
        self.left_day = left + direction * 0.75 * shown;
        self.opening = false;
        self.announce_shown(cx);
        cx.notify();
    }

    /// Puts today one fifth from the left.
    fn go_today(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(today) = self.today {
            let metrics = self.metrics(window);
            let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
            self.left_day = today as f64 - 0.2 * shown;
            self.opening = false;
            self.announce_shown(cx);
            cx.notify();
        }
    }

    /// Turns the view by `direction` from a click, sliding the days in from that side.
    fn turn_clicked(&mut self, direction: f64, window: &Window, cx: &mut Context<Self>) {
        self.turn_serial = self.turn_serial.wrapping_add(1);
        self.turn_from = Some(if direction < 0.0 {
            motion::Side::Left
        } else {
            motion::Side::Right
        });
        self.turn(direction, window, cx);
    }

    /// Shows today from a click, sliding the days in from the side today lies on.
    fn go_today_clicked(&mut self, window: &Window, cx: &mut Context<Self>) {
        let before = self.left_day;
        let Some(today) = self.today else {
            return;
        };
        self.go_today(window, cx);
        if self.left_day != before {
            self.turn_serial = self.turn_serial.wrapping_add(1);
            self.turn_from = Some(if (today as f64) < before {
                motion::Side::Left
            } else {
                motion::Side::Right
            });
            cx.notify();
        }
    }

    /// The row under `position`, from the body's bounds on the window.
    fn row_at(&self, bounds: Bounds<Pixels>, position: Point<Pixels>) -> Option<usize> {
        if !bounds.contains(&position) {
            return None;
        }
        let from_top = position.y - bounds.top() - self.rows_scroll.offset().y;
        if from_top < px(0.0) {
            return None;
        }
        let row = (f32::from(from_top) / ROW_HEIGHT).floor() as usize;
        (row < self.entries.len()).then_some(row)
    }

    /// The days a bar is drawn over, which follow the pointer while it is dragged.
    fn effective_days(&self, row: usize) -> Option<(i64, i64)> {
        if let Some(drag) = self.drag.as_ref()
            && drag.row == row
        {
            return Some((drag.start, drag.end));
        }
        let entry = self.entries.get(row)?;
        Some((entry.start?, entry.end?))
    }

    /// The dot's middle on the window for `row`, when its bar has a row and an id.
    fn link_dot_center(
        &self,
        bounds: Bounds<Pixels>,
        row: usize,
        metrics: &Metrics,
        left: f64,
    ) -> Option<Point<Pixels>> {
        let entry = self.entries.get(row)?;
        if entry.bar.row.is_none() || entry.bar.id.is_none() {
            return None;
        }
        let (start, end) = self.effective_days(row)?;
        let (x, width) = bar_rect(start, end, left, self.scale.day_width());
        let days_left = bounds.left() + px(metrics.name_width);
        let x = days_left + px(x + width) + px(LINK_DOT_OFFSET);
        let y = bounds.top()
            + self.rows_scroll.offset().y
            + px(row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5);
        Some(point(x, y))
    }

    /// Whether `position` is on the dot of `row`.
    fn link_dot_hit(
        &self,
        bounds: Bounds<Pixels>,
        row: usize,
        metrics: &Metrics,
        left: f64,
        position: Point<Pixels>,
    ) -> bool {
        if !self.link_enabled {
            return false;
        }
        let Some(center) = self.link_dot_center(bounds, row, metrics, left) else {
            return false;
        };
        let radius = LINK_DOT * 0.5 + LINK_DOT_RING;
        let dx = f32::from(position.x - center.x);
        let dy = f32::from(position.y - center.y);
        dx * dx + dy * dy <= radius * radius
    }

    /// Notes where the pointer moved while a link is dragged.
    fn link_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.link_drag.as_mut() else {
            return;
        };
        drag.pointer = position;
        if !drag.moved {
            let far = (position.x - drag.press.x).abs() > px(3.0)
                || (position.y - drag.press.y).abs() > px(3.0);
            if far {
                drag.moved = true;
            }
        }
        let (bounds, from, pointer) = (drag.bounds, drag.from, drag.pointer);
        self.link_target = self.link_target_at(bounds, pointer, from);
        cx.notify();
    }

    /// The bar at `position` that may take a link from the bar at `from`.
    fn link_target_at(
        &self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        from: usize,
    ) -> Option<usize> {
        if !self.link_enabled {
            return None;
        }
        let target = self.bar_under_pointer(bounds, position)?;
        can_take_arrow(&self.entries, from, target).then_some(target)
    }

    /// Lets go of a link: it is made when it lands on a bar that may take it.
    fn finish_link_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.link_drag.take() else {
            return;
        };
        self.edge_scroll = None;
        self.link_target = None;
        if drag.moved
            && let Some(target) = self.bar_under_pointer(drag.bounds, position)
            && can_take_arrow(&self.entries, drag.from, target)
            && let Some(after) = self
                .entries
                .get(drag.from)
                .and_then(|entry| entry.bar.id.clone())
            && let Some(row) = self
                .entries
                .get(target)
                .and_then(|entry| entry.bar.row.clone())
        {
            cx.emit(TimelineEvent::Linked { row, after });
        }
        cx.notify();
    }

    /// A bar's left edge, width and days where a pointer at `x_days` and `y_row` touches it.
    fn bar_hit(
        &self,
        row: usize,
        left: f64,
        x_days: f32,
        y_row: f32,
    ) -> Option<(f32, f32, i64, i64)> {
        let bar_top = (ROW_HEIGHT - BAR_HEIGHT) * 0.5;
        if y_row < bar_top || y_row > bar_top + BAR_HEIGHT || x_days < 0.0 {
            return None;
        }
        let (start, end) = self.effective_days(row)?;
        let (x, width) = bar_rect(start, end, left, self.scale.day_width());
        (x_days >= x && x_days < x + width).then_some((x, width, start, end))
    }

    /// The drag a pointer at `x_days` and `y_row` starts on a bar, and whether it is on
    /// the bar itself. The last 8 px at an end stretch it; a bar too narrow for both zones
    /// and a middle stretches only 4 px outside it.
    fn drag_zone(
        &self,
        row: usize,
        left: f64,
        x_days: f32,
        y_row: f32,
    ) -> Option<(DragMode, bool)> {
        let bar_top = (ROW_HEIGHT - BAR_HEIGHT) * 0.5;
        if y_row < bar_top || y_row > bar_top + BAR_HEIGHT {
            return None;
        }
        let (start, end) = self.effective_days(row)?;
        let (x, width) = bar_rect(start, end, left, self.scale.day_width());
        let on_bar = x_days >= x && x_days < x + width;
        let draggable = self
            .entries
            .get(row)
            .is_some_and(|entry| entry.bar.row.is_some());
        if !draggable {
            return None;
        }
        let narrow = width <= 8.0;
        if self.start_stretch_enabled {
            let zone_end = if narrow { x } else { x + 4.0 };
            if x_days >= x - 4.0 && x_days < zone_end {
                return Some((DragMode::StretchStart, on_bar));
            }
        }
        if self.end_stretch_enabled {
            let right = x + width;
            let zone_start = if narrow { right } else { right - 4.0 };
            if x_days >= zone_start && x_days < right + 4.0 {
                return Some((DragMode::StretchEnd, on_bar));
            }
        }
        if on_bar && self.move_enabled {
            return Some((DragMode::Move, true));
        }
        None
    }

    /// Which edge of its row a bar wholly outside the days shown puts its arrow on.
    fn edge_arrow(&self, row: usize, metrics: &Metrics, left: f64) -> Option<ArrowSide> {
        let (start, end) = self.effective_days(row)?;
        let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
        let first = left.floor() as i64;
        let last = (left + shown - 1e-4).floor() as i64;
        if end < first {
            Some(ArrowSide::Left)
        } else if start > last {
            Some(ArrowSide::Right)
        } else {
            None
        }
    }

    /// The edge arrow under a pointer at `x_days` and `y_row` in its row, if any.
    fn arrow_hit(
        &self,
        row: usize,
        metrics: &Metrics,
        left: f64,
        x_days: f32,
        y_row: f32,
    ) -> Option<ArrowSide> {
        if y_row < 8.0 || y_row > 28.0 {
            return None;
        }
        let side = self.edge_arrow(row, metrics, left)?;
        let hit = match side {
            ArrowSide::Left => (2.0..=22.0).contains(&x_days),
            ArrowSide::Right => {
                (metrics.days_width - 22.0..=metrics.days_width - 2.0).contains(&x_days)
            }
        };
        hit.then_some(side)
    }

    /// The cursor at `position`: a hand over something that opens, an open hand on a bar
    /// that may be moved.
    fn cursor_at(&self, bounds: Bounds<Pixels>, position: Point<Pixels>) -> CursorStyle {
        let Some(row) = self.row_at(bounds, position) else {
            return CursorStyle::Arrow;
        };
        let Some(entry) = self.entries.get(row) else {
            return CursorStyle::Arrow;
        };
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let x = f32::from(position.x - bounds.left());
        if x < metrics.name_width {
            return if entry.bar.opens.is_some() {
                CursorStyle::PointingHand
            } else {
                CursorStyle::Arrow
            };
        }
        let x_days = x - metrics.name_width;
        let y_row = f32::from(position.y - bounds.top() - self.rows_scroll.offset().y)
            - row as f32 * ROW_HEIGHT;
        let left = self.shown_left(&metrics);
        if self.link_dot_hit(bounds, row, &metrics, left, position) {
            return CursorStyle::PointingHand;
        }
        if self.arrow_hit(row, &metrics, left, x_days, y_row).is_some() {
            return CursorStyle::PointingHand;
        }
        if let Some((mode, _)) = self.drag_zone(row, left, x_days, y_row) {
            return match mode {
                DragMode::Move => CursorStyle::OpenHand,
                DragMode::StretchStart | DragMode::StretchEnd => CursorStyle::ResizeLeftRight,
            };
        }
        if self.bar_hit(row, left, x_days, y_row).is_some() && entry.bar.opens.is_some() {
            return CursorStyle::PointingHand;
        }
        CursorStyle::Arrow
    }

    /// The bars as the arrows between them need them.
    fn arrow_bars(&self) -> Vec<ArrowBar> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(row, entry)| {
                let (start, end) = self.effective_days(row)?;
                Some(ArrowBar {
                    row,
                    start,
                    end,
                    id: entry.bar.id.clone(),
                    after: entry.bar.after.clone(),
                    key: entry.bar.row.clone(),
                })
            })
            .collect()
    }

    /// Whether the arrow a mark names is still among the bars.
    fn marked_arrow_exists(&self, mark: &MarkedArrow) -> bool {
        let Some(later) = self
            .entries
            .iter()
            .find(|entry| entry.bar.row.as_ref() == Some(&mark.later_row))
        else {
            return false;
        };
        later.bar.after.iter().any(|id| id == &mark.earlier_id)
            && self
                .entries
                .iter()
                .any(|entry| entry.bar.id.as_deref() == Some(mark.earlier_id.as_str()))
    }

    /// The arrow under `position` that a click would mark, when linking is on.
    fn arrow_mark_at(
        &self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        metrics: &Metrics,
    ) -> Option<MarkedArrow> {
        if !self.link_enabled {
            return None;
        }
        let days_left = bounds.left() + px(metrics.name_width);
        let days_right = days_left + px(metrics.days_width);
        if position.x < days_left
            || position.x > days_right
            || position.y < bounds.top()
            || position.y > bounds.bottom()
        {
            return None;
        }
        let left = self.shown_left(metrics);
        let scroll_y = f32::from(self.rows_scroll.offset().y);
        let bars = self.arrow_bars();
        let shapes = arrow_shapes(
            bounds,
            *metrics,
            left,
            self.scale.day_width(),
            scroll_y,
            &bars,
        );
        let mut nearest: Option<(f32, MarkedArrow)> = None;
        for shape in &shapes {
            let Some(later_row) = bars.get(shape.later).and_then(|bar| bar.key.clone()) else {
                continue;
            };
            let mut distance = f32::INFINITY;
            for &(from, to) in &shape.segments {
                distance = distance.min(point_segment_distance(position, from, to));
            }
            if distance <= ARROW_HIT
                && nearest
                    .as_ref()
                    .is_none_or(|(closest, _)| distance < *closest)
            {
                nearest = Some((
                    distance,
                    MarkedArrow {
                        earlier_id: shape.earlier_id.clone(),
                        later_row,
                    },
                ));
            }
        }
        nearest.map(|(_, mark)| mark)
    }

    /// Notes a press: on an edge arrow, on a movable bar to drag it, or on a name or bar
    /// that opens something, which may be a click.
    fn pointer_down(
        &mut self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.pressed_row = None;
        self.pressed_arrow = None;
        if self.marked.take().is_some() {
            cx.notify();
        }
        let Some(row) = self.row_at(bounds, position) else {
            return;
        };
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let x = f32::from(position.x - bounds.left());
        if x < metrics.name_width {
            self.pressed_row = Some((row, position));
            return;
        }
        let x_days = x - metrics.name_width;
        let y_row = f32::from(position.y - bounds.top() - self.rows_scroll.offset().y)
            - row as f32 * ROW_HEIGHT;
        let left = self.shown_left(&metrics);
        if self.link_dot_hit(bounds, row, &metrics, left, position) {
            if self.opening {
                self.left_day = left;
                self.opening = false;
            }
            self.link_drag = Some(LinkDrag {
                from: row,
                press: position,
                pointer: position,
                moved: false,
                bounds,
            });
            self.link_target = None;
            self.start_edge_scroll(cx);
            cx.notify();
            return;
        }
        if let Some(side) = self.arrow_hit(row, &metrics, left, x_days, y_row) {
            self.pressed_arrow = Some((row, side, position));
            return;
        }
        let Some((mode, on_bar)) = self.drag_zone(row, left, x_days, y_row) else {
            if self.bar_hit(row, left, x_days, y_row).is_some() {
                self.pressed_row = Some((row, position));
            } else if let Some(mark) = self.arrow_mark_at(bounds, position, &metrics) {
                self.marked = Some(mark);
                cx.notify();
            }
            return;
        };
        let Some((start, end)) = self.effective_days(row) else {
            return;
        };
        let (x, width) = bar_rect(start, end, left, self.scale.day_width());
        if self.opening {
            self.left_day = left;
            self.opening = false;
        }
        let days_left = bounds.left() + px(metrics.name_width);
        let press_x = f32::from(position.x - days_left);
        let edge_grab = match mode {
            DragMode::Move => 0.0,
            DragMode::StretchStart => press_x - x,
            DragMode::StretchEnd => press_x - (x + width),
        };
        self.drag = Some(DragState {
            row,
            mode,
            press: position,
            pointer: position,
            press_left_day: left,
            original_start: start,
            original_end: end,
            start,
            end,
            moved: false,
            press_on_bar: on_bar,
            bounds,
            days_left,
            day_width: self.scale.day_width(),
            edge_grab,
        });
        self.start_edge_scroll(cx);
    }

    /// Which way a point at `pointer` near the days' sides moves the view along:
    /// -1 left, 1 right, 0 still.
    fn edge_scroll_dir_at(bounds: Bounds<Pixels>, pointer: Point<Pixels>) -> i8 {
        if pointer.y < bounds.top() || pointer.y > bounds.bottom() {
            return 0;
        }
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let days_left = bounds.left() + px(metrics.name_width);
        let days_right = days_left + px(metrics.days_width);
        let left = (pointer.x - days_left).abs();
        let right = (days_right - pointer.x).abs();
        let to_left = left <= px(EDGE_ZONE);
        let to_right = right <= px(EDGE_ZONE);
        if to_left && (!to_right || left <= right) {
            -1
        } else if to_right {
            1
        } else {
            0
        }
    }

    /// Which way a dragged bar at `drag` moves the view along: -1 left, 1 right, 0 still.
    fn edge_scroll_dir(drag: &DragState) -> i8 {
        Self::edge_scroll_dir_at(drag.bounds, drag.pointer)
    }

    /// Keeps the view following a dragged bar at its side until the drag ends.
    fn start_edge_scroll(&mut self, cx: &mut Context<Self>) {
        if self.edge_scroll.is_some() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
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
        });
        self.edge_scroll = Some(task);
    }

    /// One tick of the view following a dragged bar or link at its side.
    fn edge_scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(drag) = self.drag.as_ref() {
            if !drag.moved {
                return true;
            }
            let dir = Self::edge_scroll_dir(drag);
            let day_width = drag.day_width;
            if dir != 0 {
                self.left_day += f64::from(EDGE_STEP * f32::from(dir)) / f64::from(day_width);
                self.announce_shown(cx);
                self.update_drag_days(cx);
                cx.notify();
            }
            return true;
        }
        let Some(link) = self.link_drag.as_ref() else {
            return false;
        };
        if !link.moved {
            return true;
        }
        let dir = Self::edge_scroll_dir_at(link.bounds, link.pointer);
        let (bounds, pointer, from) = (link.bounds, link.pointer, link.from);
        if dir != 0 {
            let day_width = self.scale.day_width();
            self.left_day += f64::from(EDGE_STEP * f32::from(dir)) / f64::from(day_width);
            self.announce_shown(cx);
            self.link_target = self.link_target_at(bounds, pointer, from);
            cx.notify();
        }
        true
    }

    /// Notes where the pointer moved while a bar is dragged and moves the bar's days.
    fn drag_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        drag.pointer = position;
        if !drag.moved {
            let far = (position.x - drag.press.x).abs() > px(3.0)
                || (position.y - drag.press.y).abs() > px(3.0);
            if far {
                drag.moved = true;
                cx.notify();
            }
        }
        self.update_drag_days(cx);
    }

    /// Works out the days a dragged bar now covers and draws them.
    fn update_drag_days(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_ref() else {
            return;
        };
        if !drag.moved {
            return;
        }
        let dw = drag.day_width;
        let half = dw * 0.5;
        let (start, end) = match drag.mode {
            DragMode::Move => {
                let dx = f32::from(drag.pointer.x - drag.press.x);
                let shift = day_at_pixel(dx + half, self.left_day - drag.press_left_day, dw);
                (drag.original_start + shift, drag.original_end + shift)
            }
            DragMode::StretchStart => {
                let edge = f32::from(drag.pointer.x - drag.days_left) - drag.edge_grab;
                let wanted = day_at_pixel(edge + half, self.left_day, dw);
                (
                    stretch_start_day(wanted, drag.original_end),
                    drag.original_end,
                )
            }
            DragMode::StretchEnd => {
                let edge = f32::from(drag.pointer.x - drag.days_left) - drag.edge_grab;
                let boundary = day_at_pixel(edge + half, self.left_day, dw);
                let end = stretch_end_day(boundary - 1, drag.original_start);
                (drag.original_start, end)
            }
        };
        if let Some(drag) = self.drag.as_mut()
            && (drag.start != start || drag.end != end)
        {
            drag.start = start;
            drag.end = end;
            cx.notify();
        }
    }

    /// Lets go of a dragged bar: it stays where it was put, or goes back when it did not
    /// move; a press without a drag opens its sheet instead.
    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.edge_scroll = None;
        if drag.moved {
            if (drag.start != drag.original_start || drag.end != drag.original_end)
                && let Some(entry) = self.entries.get_mut(drag.row)
            {
                entry.start = Some(drag.start);
                entry.end = Some(drag.end);
                if let Some(row) = entry.bar.row.clone() {
                    cx.emit(TimelineEvent::Moved {
                        row,
                        start: day_text(day_from_days(drag.start)),
                        end: day_text(day_from_days(drag.end)),
                    });
                }
            }
        } else if drag.press_on_bar
            && let Some(entry) = self.entries.get(drag.row)
            && let Some(opens) = entry.bar.opens.clone()
        {
            cx.emit(TimelineEvent::Opened(opens));
        }
        cx.notify();
    }

    /// Lets the button go: a press and release in place on a name or bar opens its sheet.
    fn pointer_up(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.link_drag.is_some() {
            self.finish_link_drag(position, cx);
            return;
        }
        if self.drag.is_some() {
            self.finish_drag(cx);
            return;
        }
        if let Some((row, _, press)) = self.pressed_arrow.take() {
            let still = (position.x - press.x).abs() <= px(CLICK_SLOP)
                && (position.y - press.y).abs() <= px(CLICK_SLOP);
            if still
                && let Some(entry) = self.entries.get(row)
                && let Some(start) = entry.start
                && let Some((width, _)) = self.measured
            {
                let metrics = Metrics::new(width);
                let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
                self.left_day = start as f64 - 0.2 * shown;
                self.opening = false;
                self.announce_shown(cx);
                cx.notify();
            }
            return;
        }
        let Some((row, press)) = self.pressed_row.take() else {
            return;
        };
        let still = (position.x - press.x).abs() <= px(CLICK_SLOP)
            && (position.y - press.y).abs() <= px(CLICK_SLOP);
        if !still {
            return;
        }
        let Some(opens) = self
            .entries
            .get(row)
            .and_then(|entry| entry.bar.opens.clone())
        else {
            return;
        };
        cx.emit(TimelineEvent::Opened(opens));
    }

    /// The row whose bar is under `position`, if any.
    fn bar_under_pointer(&self, bounds: Bounds<Pixels>, position: Point<Pixels>) -> Option<usize> {
        let row = self.row_at(bounds, position)?;
        let metrics = Metrics::new(f32::from(bounds.size.width));
        let x_days = f32::from(position.x - bounds.left()) - metrics.name_width;
        let y_row = f32::from(position.y - bounds.top() - self.rows_scroll.offset().y)
            - row as f32 * ROW_HEIGHT;
        let left = self.shown_left(&metrics);
        self.bar_hit(row, left, x_days, y_row).map(|_| row)
    }

    /// Moves the keys a row down or up, keeping the marked row in view.
    fn step_selected(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            self.selected = None;
            return;
        }
        let next = match (self.selected, down) {
            (None, _) => 0,
            (Some(index), true) => (index + 1).min(self.entries.len() - 1),
            (Some(index), false) => index.saturating_sub(1),
        };
        self.selected = Some(next);
        self.reveal = Some(next);
        self.rows_scroll.scroll_to_item(next);
        cx.notify();
    }

    fn on_up(&mut self, _: &TimelineUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.step_selected(false, cx);
    }

    fn on_down(&mut self, _: &TimelineDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.step_selected(true, cx);
    }

    /// Opens the sheet of the marked row, when it opens one.
    fn on_enter(&mut self, _: &TimelineEnter, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(opens) = self
            .selected
            .and_then(|index| self.entries.get(index))
            .and_then(|entry| entry.bar.opens.clone())
        else {
            return;
        };
        cx.emit(TimelineEvent::Opened(opens));
    }

    /// Moves the view by a quarter of what is shown, left when `direction` is -1.
    fn pan_quarter(&mut self, direction: f64, window: &Window, cx: &mut Context<Self>) {
        let metrics = self.metrics(window);
        let left = self.shown_left(&metrics);
        let shown = f64::from(metrics.days_width) / f64::from(self.scale.day_width());
        self.left_day = left + direction * 0.25 * shown;
        self.opening = false;
        self.announce_shown(cx);
        cx.notify();
    }

    fn on_left(&mut self, _: &TimelineLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.pan_quarter(-1.0, window, cx);
    }

    fn on_right(&mut self, _: &TimelineRight, window: &mut Window, cx: &mut Context<Self>) {
        self.pan_quarter(1.0, window, cx);
    }

    fn on_home(&mut self, _: &TimelineHome, window: &mut Window, cx: &mut Context<Self>) {
        self.go_today(window, cx);
    }

    /// Escape stops a drag in progress or takes the mark away; Backspace or Delete takes
    /// a marked arrow away.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                let mut handled = false;
                if self.link_drag.take().is_some() {
                    self.edge_scroll = None;
                    self.link_target = None;
                    handled = true;
                }
                if self.marked.take().is_some() {
                    handled = true;
                }
                if self.drag.take().is_some() {
                    self.edge_scroll = None;
                    handled = true;
                }
                if !handled {
                    return;
                }
                self.cursor = CursorStyle::Arrow;
                cx.notify();
                cx.stop_propagation();
                window.prevent_default();
            }
            "backspace" | "delete" => {
                if !self.link_enabled {
                    return;
                }
                let Some(mark) = self.marked.take() else {
                    return;
                };
                cx.notify();
                cx.stop_propagation();
                window.prevent_default();
                cx.emit(TimelineEvent::Unlinked {
                    row: mark.later_row,
                    after: mark.earlier_id,
                });
            }
            _ => {}
        }
    }

    /// One row: its name and detail at the left, its bar at its days.
    fn render_row(
        &self,
        index: usize,
        entry: &Entry,
        metrics: Metrics,
        left: f64,
        colors: ThemeColors,
    ) -> AnyElement {
        let mut days = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden();
        let dragged = self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.row == index && drag.moved);
        let outlined = if self.link_drag.is_some() {
            self.link_target == Some(index)
        } else {
            self.hovered_bar == Some(index) || dragged
        };
        if let Some((start, end)) = self.effective_days(index) {
            let (x, width) = bar_rect(start, end, left, self.scale.day_width());
            if x + width > 0.0 && x < metrics.days_width {
                days = days.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px((ROW_HEIGHT - BAR_HEIGHT) * 0.5))
                        .w(px(width))
                        .h(px(BAR_HEIGHT))
                        .rounded(px(4.0))
                        .bg(colors.wait_line)
                        .when(outlined, |this| this.border_1().border_color(colors.main)),
                );
            }
            let dot_shown = self.link_enabled
                && self.hovered_row == Some(index)
                && entry.bar.row.is_some()
                && entry.bar.id.is_some();
            if dot_shown {
                let center = x + width + LINK_DOT_OFFSET;
                let outer = LINK_DOT + LINK_DOT_RING * 2.0;
                days = days.child(
                    div()
                        .absolute()
                        .left(px(center - outer * 0.5))
                        .top(px(ROW_HEIGHT * 0.5 - outer * 0.5))
                        .size(px(outer))
                        .rounded(px(outer * 0.5))
                        .bg(colors.bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(LINK_DOT))
                                .rounded(px(LINK_DOT * 0.5))
                                .bg(colors.main),
                        ),
                );
            }
        }
        if let Some(side) = self.edge_arrow(index, &metrics, left) {
            let (icon, x) = match side {
                ArrowSide::Left => (icons::CHEVRON_LEFT, 5.0),
                ArrowSide::Right => (icons::CHEVRON_RIGHT, metrics.days_width - 19.0),
            };
            days = days.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px((ROW_HEIGHT - 14.0) * 0.5))
                    .size(px(14.0))
                    .child(
                        gpui::svg()
                            .data(icon)
                            .flex_none()
                            .size(px(14.0))
                            .text_color(colors.soft),
                    ),
            );
        }
        let mut name = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h_full()
            .w_full()
            .min_w_0()
            .px(px(6.0))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_body()
                    .text_color(colors.ink)
                    .child(entry.bar.name.clone()),
            );
        if !entry.bar.detail.is_empty() {
            name = name.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_body()
                    .text_color(colors.soft)
                    .child(entry.bar.detail.clone()),
            );
        }
        div()
            .id(("timeline-row", index))
            .relative()
            .flex_none()
            .flex()
            .h(px(ROW_HEIGHT))
            .w_full()
            .border_b_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex_none()
                    .w(px(metrics.name_width))
                    .h_full()
                    .min_w_0()
                    .overflow_hidden()
                    .when(
                        self.hovered_row == Some(index) || self.selected == Some(index),
                        |this| this.bg(colors.hover),
                    )
                    .child(name),
            )
            .child(days)
            .into_any_element()
    }
}

impl EventEmitter<TimelineEvent> for TimelineView {}

impl Focusable for TimelineView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Registers the timeline's key bindings under the key context `Timeline`. Call once at
/// start-up.
pub fn bind_timeline_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", TimelineUp, Some("Timeline")),
        KeyBinding::new("down", TimelineDown, Some("Timeline")),
        KeyBinding::new("left", TimelineLeft, Some("Timeline")),
        KeyBinding::new("right", TimelineRight, Some("Timeline")),
        KeyBinding::new("home", TimelineHome, Some("Timeline")),
        KeyBinding::new("enter", TimelineEnter, Some("Timeline")),
    ]);
}

impl Render for TimelineView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let metrics = self.metrics(window);
        let left = self.shown_left(&metrics);
        let today_button = Button::new("timeline-today", "Today")
            .plain()
            .on_click(cx.listener(|this, _, window, cx| this.go_today_clicked(window, cx)));
        let previous = Button::new("timeline-previous", "")
            .plain()
            .icon_only(icons::CHEVRON_LEFT)
            .on_click(cx.listener(|this, _, window, cx| this.turn_clicked(-1.0, window, cx)));
        let next = Button::new("timeline-next", "")
            .plain()
            .icon_only(icons::CHEVRON_RIGHT)
            .on_click(cx.listener(|this, _, window, cx| this.turn_clicked(1.0, window, cx)));
        let (first, last) = self.shown_days(&metrics, left);
        let dw = self.scale.day_width();
        let mut line_two = Vec::new();
        match self.scale {
            Scale::Days | Scale::Weeks => {
                for number in first..=last {
                    let day = day_from_days(number);
                    if self.scale == Scale::Weeks && weekday(day) != 0 {
                        continue;
                    }
                    let x = ((number as f64 - left) * f64::from(dw)) as f32;
                    let (x, width) = if self.scale == Scale::Days {
                        (x, dw)
                    } else {
                        (x + dw / 2.0 - 12.0, 24.0)
                    };
                    if x >= 0.0 && x + width <= metrics.days_width {
                        line_two.push(self.day_label(
                            number,
                            day.day.to_string(),
                            x,
                            width,
                            colors,
                        ));
                    }
                }
            }
            Scale::Months => {
                let first_day = day_from_days(first);
                let mut anchor = days_from_civil(Day {
                    year: first_day.year,
                    month: first_day.month,
                    day: 1,
                });
                while anchor <= last {
                    let day = day_from_days(anchor);
                    let x = ((anchor as f64 - left) * f64::from(dw)) as f32 + 4.0;
                    let name = short_month(day.month);
                    if x >= 0.0 && x + meta_text_width(window, name) <= metrics.days_width {
                        line_two.push(
                            div()
                                .absolute()
                                .left(px(x))
                                .top_0()
                                .h(px(LINE_TWO))
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .whitespace_nowrap()
                                        .text_meta()
                                        .text_color(colors.soft)
                                        .child(name),
                                )
                                .into_any_element(),
                        );
                    }
                    anchor = if day.month == 12 {
                        days_from_civil(Day {
                            year: day.year + 1,
                            month: 1,
                            day: 1,
                        })
                    } else {
                        days_from_civil(Day {
                            year: day.year,
                            month: day.month + 1,
                            day: 1,
                        })
                    };
                }
            }
        }
        let line_two = div()
            .relative()
            .flex_none()
            .h(px(LINE_TWO))
            .w_full()
            .overflow_hidden()
            .children(line_two);
        let labels = self.period_labels(window, &metrics, left);
        let line_one = div()
            .relative()
            .flex_none()
            .h(px(LINE_ONE))
            .w_full()
            .overflow_hidden()
            .children(labels.into_iter().map(|(text, x)| {
                div()
                    .absolute()
                    .left(px(x))
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(text),
                    )
            }));
        let header = div()
            .flex_none()
            .h(px(HEADER_HEIGHT))
            .flex()
            .border_b_1()
            .border_color(colors.edge)
            .child(
                div()
                    .flex_none()
                    .w(px(metrics.name_width))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().flex_none().h(px(LINE_ONE)))
                    .child(
                        div()
                            .flex_none()
                            .h(px(LINE_TWO))
                            .flex()
                            .items_center()
                            .px(px(6.0))
                            .min_w_0()
                            .truncate()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(self.name_heading.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .relative()
                    .flex_none()
                    .w(px(metrics.days_width))
                    .h_full()
                    .overflow_hidden()
                    .child(line_one)
                    .child(line_two),
            );
        let view = cx.entity().downgrade();
        let size_state = self.size_state.clone();
        let measure = canvas(
            move |bounds, _window, cx| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                if size_state.get() != Some((width, height)) {
                    size_state.set(Some((width, height)));
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |this, cx| this.layout_measured(width, height, cx));
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let scale = self.scale;
        let today = self.today;
        let hovered_row = self.hovered_row;
        let selected = self.selected;
        let rows_scroll = self.rows_scroll.clone();
        let grid = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                paint_grid(
                    bounds,
                    window,
                    metrics,
                    scale,
                    today,
                    left,
                    hovered_row,
                    selected,
                    rows_scroll,
                    colors,
                );
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let drag_box = self.drag.as_ref().filter(|drag| drag.moved).map(|drag| {
            let text = drag_box_text(drag.start, drag.end);
            let (bar_x, bar_width) = bar_rect(drag.start, drag.end, left, self.scale.day_width());
            let box_width = 16.0 + text.chars().count() as f32 * 6.2;
            let x = (bar_x + bar_width * 0.5 - box_width * 0.5)
                .clamp(0.0, (metrics.days_width - box_width).max(0.0));
            let scroll_y = f32::from(self.rows_scroll.offset().y);
            let top =
                HEADING_HEIGHT + HEADER_HEIGHT + drag.row as f32 * ROW_HEIGHT + scroll_y - 19.0;
            div()
                .absolute()
                .left(px(metrics.name_width + x))
                .top(px(top))
                .child(Tooltip::new(text))
                .into_any_element()
        });
        let arrow_bars = self.arrow_bars();
        let arrow_scroll = self.rows_scroll.clone();
        let arrow_width = scale.day_width();
        let marked_for_arrows = self.marked.clone();
        let dependencies = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let scroll_y = f32::from(arrow_scroll.offset().y);
                paint_dependencies(
                    bounds,
                    window,
                    metrics,
                    left,
                    arrow_width,
                    scroll_y,
                    &arrow_bars,
                    marked_for_arrows.as_ref(),
                    colors,
                );
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let link_line = self.link_drag.as_ref().and_then(|link| {
            let (start, end) = self.effective_days(link.from)?;
            Some((start, end, link.from, link.pointer))
        });
        let line_scroll = self.rows_scroll.clone();
        let day_width = scale.day_width();
        let body_bounds = self.body_bounds.clone();
        let hover_entity = cx.entity().downgrade();
        let hover_read = body_bounds.clone();
        let exit_entity = cx.entity().downgrade();
        let down_entity = cx.entity().downgrade();
        let down_read = body_bounds.clone();
        let up_entity = cx.entity().downgrade();
        let scroll_entity = cx.entity().downgrade();
        let scroll_read = body_bounds.clone();
        let tracker = canvas(
            move |bounds, _, _| {
                body_bounds.set(Some(bounds));
            },
            move |bounds, _, window, _| {
                if let Some((start, end, row, pointer)) = link_line {
                    let (x, width) = bar_rect(start, end, left, day_width);
                    let days_left = bounds.left() + px(metrics.name_width);
                    let from = point(
                        days_left + px(x + width) + px(LINK_DOT_OFFSET),
                        bounds.top()
                            + line_scroll.offset().y
                            + px(row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5),
                    );
                    paint_slanted_line(window, from, pointer, colors.main, 1.5);
                }
                let entity = hover_entity.clone();
                let bounds_cell = hover_read.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let bounds = bounds_cell.get();
                    entity
                        .update(cx, |this, cx| {
                            if this.drag.is_some() {
                                this.drag_moved(event.position, cx);
                            }
                            if this.link_drag.is_some() {
                                this.link_moved(event.position, cx);
                            }
                            let row = bounds.and_then(|bounds| this.row_at(bounds, event.position));
                            let bar = bounds
                                .and_then(|bounds| this.bar_under_pointer(bounds, event.position));
                            let cursor = if this.link_drag.is_some() {
                                CursorStyle::Crosshair
                            } else {
                                match this.drag.as_ref() {
                                    Some(drag) => match (drag.mode, drag.moved) {
                                        (DragMode::Move, true) => CursorStyle::ClosedHand,
                                        (DragMode::Move, false) => CursorStyle::OpenHand,
                                        _ => CursorStyle::ResizeLeftRight,
                                    },
                                    None => bounds.map_or(CursorStyle::Arrow, |b| {
                                        this.cursor_at(b, event.position)
                                    }),
                                }
                            };
                            if this.hovered_row != row
                                || this.hovered_bar != bar
                                || this.cursor != cursor
                            {
                                this.hovered_row = row;
                                this.hovered_bar = bar;
                                this.cursor = cursor;
                                cx.notify();
                            }
                        })
                        .ok();
                });
                let entity = exit_entity.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    entity
                        .update(cx, |this, cx| {
                            if this.hovered_row.take().is_some()
                                || this.hovered_bar.take().is_some()
                            {
                                this.cursor = CursorStyle::Arrow;
                                cx.notify();
                            }
                        })
                        .ok();
                });
                let down_entity = down_entity.clone();
                let down_read = down_read.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                        return;
                    }
                    let bounds = down_read.get();
                    let focus = down_entity
                        .update(cx, |this, cx| {
                            if let Some(bounds) = bounds {
                                this.pointer_down(bounds, event.position, cx);
                            }
                            this.focus_handle.clone()
                        })
                        .ok();
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                });
                let up_entity = up_entity.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                        return;
                    }
                    up_entity
                        .update(cx, |this, cx| this.pointer_up(event.position, cx))
                        .ok();
                });
                let scroll_entity = scroll_entity.clone();
                let scroll_read = scroll_read.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let bounds = scroll_read.get();
                    if bounds.is_some_and(|bounds| !bounds.contains(&event.position)) {
                        return;
                    }
                    let delta = event.delta.pixel_delta(window.line_height());
                    let Some(delta) = sideways_delta(delta, event.modifiers.shift) else {
                        return;
                    };
                    let moved = scroll_entity
                        .update(cx, |this, cx| {
                            let Some(bounds) = bounds else {
                                return false;
                            };
                            let metrics = Metrics::new(f32::from(bounds.size.width));
                            let left = this.shown_left(&metrics);
                            let dw = f64::from(this.scale.day_width());
                            this.left_day = left - f64::from(delta) / dw;
                            this.opening = false;
                            this.announce_shown(cx);
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if moved {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let more = self.more.clone();
        let viewport_height = f32::from(self.rows_scroll.bounds().size.height);
        let scroll_top = -f32::from(self.rows_scroll.offset().y);
        let margin = 4.0 * ROW_HEIGHT;
        let first_visible = ((scroll_top - margin) / ROW_HEIGHT).floor().max(0.0) as usize;
        let last_visible = ((scroll_top + viewport_height + margin) / ROW_HEIGHT)
            .ceil()
            .max(0.0) as usize;
        let marked = self.marked.clone();
        let rows_list = (0..self.entries.len())
            .map(|index| {
                let entry = &self.entries[index];
                let kept = viewport_height <= 0.0
                    || (index >= first_visible && index <= last_visible)
                    || self.selected == Some(index)
                    || self.reveal == Some(index)
                    || self.hovered_row == Some(index)
                    || self.hovered_bar == Some(index)
                    || self.pressed_row.map(|(row, _)| row) == Some(index)
                    || self.pressed_arrow.map(|(row, _, _)| row) == Some(index)
                    || self.drag.as_ref().is_some_and(|drag| drag.row == index)
                    || self
                        .link_drag
                        .as_ref()
                        .is_some_and(|drag| drag.from == index)
                    || self.link_target == Some(index)
                    || marked.as_ref().is_some_and(|mark| {
                        entry.bar.row.as_ref() == Some(&mark.later_row)
                            || entry.bar.id.as_deref() == Some(mark.earlier_id.as_str())
                    });
                if kept {
                    self.render_row(index, entry, metrics, left, colors)
                } else {
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(ROW_HEIGHT))
                        .into_any_element()
                }
            })
            .collect::<Vec<_>>();
        if self.reveal.take().is_some() {
            let view = cx.entity();
            window.defer(cx, move |_window, cx| {
                view.update(cx, |_, cx| cx.notify());
            });
        }
        let rows = div()
            .id(("timeline-rows", cx.entity_id()))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.rows_scroll)
            .children(rows_list)
            .when_some(more, |rows, more| {
                rows.child(render_more(more, metrics, colors, cx))
            });
        let body = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(grid)
            .child(dependencies)
            .child(rows)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .h_full()
                    .w(px(10.0))
                    .child(Scrollbar::vertical("timeline-scrollbar", &self.rows_scroll)),
            )
            .child(tracker);
        let body: AnyElement = if self.turn_serial == 0 {
            body.into_any_element()
        } else {
            motion::Appear::new(("timeline-body-appear", self.turn_serial), body)
                .from(self.turn_from.unwrap_or(motion::Side::Left))
                .distance(12.0)
                .duration(motion::QUICK)
                .into_any_element()
        };
        div()
            .id(("timeline-view", cx.entity_id()))
            .track_focus(&self.focus_handle)
            .key_context("Timeline")
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_enter))
            .relative()
            .cursor(self.cursor)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(
                div()
                    .flex_none()
                    .h(px(HEADING_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_strong()
                            .text_color(colors.ink)
                            .child(self.shown_title(&metrics, left)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(8.0))
                            .child(self.segmented.clone())
                            .child(today_button)
                            .child(previous)
                            .child(next),
                    ),
            )
            .child(header)
            .child(body)
            .child(measure)
            .child(self.room.probe(cx.entity().downgrade()))
            .when_some(drag_box, |this, drag_box| this.child(drag_box))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_round_trip_at_every_width_and_a_stretch_stops_at_one_day() {
        for day_width in [32.0_f32, 12.0, 4.0] {
            let left = 42.25;
            for day in [0_i64, 100, 20_000, 20_700] {
                let x = pixel_of_day(day, left, day_width);
                assert_eq!(day_at_pixel(x + day_width * 0.5, left, day_width), day);
                assert_eq!(
                    pixel_of_day(day_at_pixel(x + 0.25, left, day_width), left, day_width),
                    x
                );
            }
        }
        assert_eq!(stretch_start_day(12, 10), 10);
        assert_eq!(stretch_end_day(9, 10), 10);
        assert_eq!(stretch_start_day(8, 10), 8);
        assert_eq!(stretch_end_day(14, 10), 14);
    }

    #[test]
    fn a_link_cannot_come_from_itself_a_bar_it_follows_or_a_circle() {
        let bar = |id: &str, after: &[&str]| -> Entry {
            entry_from(TimelineBar {
                row: Some(Json::String(id.to_string())),
                id: Some(id.to_string()),
                name: id.to_string(),
                detail: String::new(),
                start: Some("2026-12-01".to_string()),
                end: Some("2026-12-02".to_string()),
                after: after.iter().map(|id| (*id).to_string()).collect(),
                opens: None,
            })
        };
        // A, then B after A, then C after B.
        let chain = [bar("a", &[]), bar("b", &["a"]), bar("c", &["b"])];
        assert!(!can_take_arrow(&chain, 0, 0));
        assert!(!can_take_arrow(&chain, 0, 1));
        assert!(!can_take_arrow(&chain, 1, 2));
        assert!(!can_take_arrow(&chain, 1, 0));
        assert!(!can_take_arrow(&chain, 2, 0));
        assert!(can_take_arrow(&chain, 0, 2));
        let extra = [
            bar("a", &[]),
            bar("b", &["a"]),
            bar("c", &["b"]),
            bar("d", &[]),
        ];
        assert!(can_take_arrow(&extra, 0, 3));
        assert!(can_take_arrow(&extra, 3, 0));
        assert!(can_take_arrow(&extra, 2, 3));
    }
}
