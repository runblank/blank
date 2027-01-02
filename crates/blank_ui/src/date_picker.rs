use blank_theme::ActiveTheme;
use gpui::{
    Anchor, AnchoredPositionMode, App, Bounds, BoxShadow, ClickEvent, Context, CursorStyle, Div,
    ElementId, EntityId, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding,
    MouseDownEvent, Pixels, SharedString, Stateful, Subscription, Window, actions, anchored,
    canvas, deferred, div, point, prelude::*, px, size, svg,
};

use crate::motion::{Appear, Leave, QUICK, Side};
use crate::sizes::{CORNER_CONTAINER, CORNER_SMALL};
use crate::{
    Button, TextStyles,
    field::{FieldSize, field_frame},
    icons,
};

actions!(
    date_picker,
    [
        Open, Clear, Left, Right, Up, Down, PrevMonth, NextMonth, PrevYear, NextYear, FirstDay,
        LastDay, Pick, Dismiss, NextFocus, PrevFocus,
    ]
);

/// Events emitted by a [`DatePicker`].
#[derive(Clone, PartialEq, Eq)]
pub enum DatePickerEvent {
    /// A day was picked, as `YYYY-MM-DD`.
    Picked(String),
    /// The day was cleared.
    Cleared,
    /// The month was closed without a pick.
    Closed,
}

const POPUP_WIDTH: f32 = 242.0;
const POPUP_PAD: f32 = 8.0;
const DAY_CELL_WIDTH: f32 = 32.0;
const DAY_CELL_HEIGHT: f32 = 24.0;
const WEEKDAY_ROW: f32 = 20.0;
const HEADER_ROW: f32 = 28.0;
const FOOTER_ROW: f32 = 32.0;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS_MONDAY: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const WEEKDAYS_SUNDAY: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// A day in the calendar. Valid days run from 1900-01-01 to 2199-12-31.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Day {
    pub(crate) year: i32,
    pub(crate) month: u8,
    pub(crate) day: u8,
}

const MIN_YEAR: i32 = 1900;
const MAX_YEAR: i32 = 2199;

/// Whether `year` is a leap year in the Gregorian calendar.
fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// How many days the month has.
pub(crate) fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Days since 1970-01-01 for a date in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The date for days since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m, d)
}

impl Day {
    /// A valid day, clamped to the range the picker works in.
    fn clamped(year: i64, month: i64, day: i64) -> Self {
        let days = days_from_civil(year, month, day);
        let min = days_from_civil(MIN_YEAR as i64, 1, 1);
        let max = days_from_civil(MAX_YEAR as i64, 12, 31);
        let days = days.clamp(min, max);
        let (y, m, d) = civil_from_days(days);
        Self {
            year: y as i32,
            month: m as u8,
            day: d as u8,
        }
    }

    /// Adds a number of days, keeping within the range.
    pub(crate) fn add_days(self, delta: i64) -> Self {
        let days = days_from_civil(self.year as i64, self.month as i64, self.day as i64) + delta;
        let min = days_from_civil(MIN_YEAR as i64, 1, 1);
        let max = days_from_civil(MAX_YEAR as i64, 12, 31);
        let (y, m, d) = civil_from_days(days.clamp(min, max));
        Self {
            year: y as i32,
            month: m as u8,
            day: d as u8,
        }
    }

    /// Turns the calendar by months, keeping the day's number or the month's last day when
    /// it has fewer.
    pub(crate) fn add_months(self, months: i32) -> Self {
        let index = self.year * 12 + (self.month as i32 - 1) + months;
        let year = index.div_euclid(12);
        let month = index.rem_euclid(12) as u8 + 1;
        if year < MIN_YEAR {
            return Self::clamped(MIN_YEAR as i64, 1, 1);
        }
        if year > MAX_YEAR {
            return Self::clamped(MAX_YEAR as i64, 12, 31);
        }
        let day = self.day.min(days_in_month(year, month));
        Self { year, month, day }
    }

    /// The day of the week, Monday as 0 and Sunday as 6.
    fn weekday_monday_zero(self) -> u8 {
        let days = days_from_civil(self.year as i64, self.month as i64, self.day as i64);
        (days + 3).rem_euclid(7) as u8
    }

    /// The day as `YYYY-MM-DD`.
    pub(crate) fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// The day as the app shows it, always with its year: `Dec 24, 2026`.
    fn shown(self) -> String {
        format!(
            "{} {}, {}",
            MONTHS_SHORT[self.month as usize - 1],
            self.day,
            self.year
        )
    }

    /// The month and year: `December 2026`.
    pub(crate) fn month_title(self) -> String {
        format!("{} {}", MONTHS[self.month as usize - 1], self.year)
    }
}

/// The column the 1st of a month sits in, Monday first or Sunday first.
pub(crate) fn first_column(year: i32, month: u8, sunday_first: bool) -> usize {
    let weekday = Day {
        year,
        month,
        day: 1,
    }
    .weekday_monday_zero();
    if sunday_first {
        ((weekday + 1) % 7) as usize
    } else {
        weekday as usize
    }
}

/// Reads `YYYY-MM-DD`, or `None` when the text is not a real day.
pub(crate) fn parse_day(text: &str) -> Option<Day> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if bytes.iter().enumerate().any(|(index, byte)| {
        if matches!(index, 4 | 7) {
            *byte != b'-'
        } else {
            !byte.is_ascii_digit()
        }
    }) {
        return None;
    }
    let year: i32 = text[0..4].parse().ok()?;
    let month: u8 = text[5..7].parse().ok()?;
    let day: u8 = text[8..10].parse().ok()?;
    if !(MIN_YEAR..=MAX_YEAR).contains(&year) || !(1..=12).contains(&month) {
        return None;
    }
    if day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some(Day { year, month, day })
}

/// A field that shows a day and opens a month to pick from. A GPUI entity: create it with
/// `cx.new(|cx| DatePicker::new(window, cx).with_today("2026-12-20").with_day(Some("2026-12-24")))`.
pub struct DatePicker {
    focus_handle: FocusHandle,
    day: Option<Day>,
    today: Option<Day>,
    clearable: bool,
    empty_label: SharedString,
    size: FieldSize,
    disabled: bool,
    sunday_first: bool,
    open: bool,
    /// The day the keys are on while the month is open.
    cursor: Option<Day>,
    field_bounds: Option<Bounds<Pixels>>,
    popup_bounds: Option<Bounds<Pixels>>,
    month: Leave<()>,
    open_instant: bool,
    days_from: Side,
    days_skip: bool,
    _focus: [Subscription; 2],
}

impl DatePicker {
    /// Creates a field with no day.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        let focus = [
            cx.on_focus(&focus_handle, window, |_this, _window, cx| {
                cx.notify();
            }),
            cx.on_blur(&focus_handle, window, |this, _window, cx| {
                if this.open {
                    this.open = false;
                    cx.emit(DatePickerEvent::Closed);
                }
                cx.notify();
            }),
        ];
        Self {
            focus_handle,
            day: None,
            today: None,
            clearable: false,
            empty_label: "No date".into(),
            size: FieldSize::Regular,
            disabled: false,
            sunday_first: false,
            open: false,
            cursor: None,
            field_bounds: None,
            popup_bounds: None,
            month: Leave::new().distance(4.0).appear(4.0, QUICK),
            open_instant: false,
            days_from: Side::Right,
            days_skip: true,
            _focus: focus,
        }
    }

    /// Builder: the day shown, as `YYYY-MM-DD`, or `None`. Text that is not a real day counts
    /// as none.
    pub fn with_day(mut self, day: Option<&str>) -> Self {
        self.day = day.and_then(parse_day);
        self
    }

    /// Builder: today's day as `YYYY-MM-DD`. The field never reads a clock.
    pub fn with_today(mut self, today: &str) -> Self {
        self.today = parse_day(today);
        self
    }

    /// Builder: whether the day may be cleared.
    pub fn with_clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }

    /// Builder: the quiet words shown when there is no day. They are `No date` by default.
    pub fn with_empty_label(mut self, label: impl Into<SharedString>) -> Self {
        self.empty_label = label.into();
        self
    }

    /// Builder: how tall the field is.
    pub fn with_size(mut self, size: FieldSize) -> Self {
        self.size = size;
        self
    }

    /// Builder: whether the week starts on Sunday instead of Monday.
    pub fn with_sunday_first(mut self, sunday_first: bool) -> Self {
        self.sunday_first = sunday_first;
        self
    }

    /// Builder: disables the field: words in `ink_4`, no pointer and not a tab stop.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.focus_handle = self.focus_handle.clone().tab_stop(!disabled);
        self
    }

    /// The day shown, as `YYYY-MM-DD`, or `None`.
    pub fn day(&self) -> Option<String> {
        self.day.map(Day::iso)
    }

    /// Whether the month is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Replaces the day. Text that is not a real day counts as none.
    pub fn set_day(&mut self, day: Option<&str>, cx: &mut Context<Self>) {
        self.day = day.and_then(parse_day);
        if self.open
            && let Some(chosen) = self.day
        {
            self.cursor = Some(chosen);
        }
        cx.notify();
    }

    /// Opens the month, with the keyboard on the field. A caller uses this to show the month
    /// open without a click.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus_handle, cx);
        self.open_instant = true;
        self.show_month();
        cx.notify();
    }

    /// Closes the month without a pick.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.emit(DatePickerEvent::Closed);
            cx.notify();
        }
    }

    /// Shows the month of the chosen day, with the keys on it, or today's month with the keys
    /// on today when no day is chosen.
    fn show_month(&mut self) {
        if self.open {
            return;
        }
        self.open = true;
        self.days_skip = true;
        let base = self.day.or(self.today).unwrap_or(Day {
            year: 2000,
            month: 1,
            day: 1,
        });
        self.cursor = Some(base);
    }

    /// Picks a day, closes the month and tells the caller.
    fn pick_day(&mut self, day: Day, cx: &mut Context<Self>) {
        self.day = Some(day);
        self.cursor = Some(day);
        self.open = false;
        cx.emit(DatePickerEvent::Picked(day.iso()));
        cx.notify();
    }

    /// Turns the month the keys are on to the month before or after, keeping the day's number
    /// or the month's last day when it has fewer.
    fn turn_months(&mut self, months: i32, animate: bool, cx: &mut Context<Self>) {
        if let Some(cursor) = self.cursor {
            self.cursor = Some(cursor.add_months(months));
            self.days_skip = !animate;
            if animate {
                self.days_from = if months < 0 { Side::Left } else { Side::Right };
            }
            cx.notify();
        }
    }

    fn on_open(&mut self, _: &Open, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.open_instant = true;
        self.show_month();
        cx.notify();
    }

    fn on_clear(&mut self, _: &Clear, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || !self.clearable {
            return;
        }
        if self.day.take().is_some() {
            cx.emit(DatePickerEvent::Cleared);
            cx.notify();
        }
    }

    fn move_cursor(&mut self, delta: i64, cx: &mut Context<Self>) {
        if let Some(cursor) = self.cursor {
            self.cursor = Some(cursor.add_days(delta));
            cx.notify();
        }
    }

    fn on_left(&mut self, _: &Left, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(-1, cx);
    }

    fn on_right(&mut self, _: &Right, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(1, cx);
    }

    fn on_up(&mut self, _: &Up, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(-7, cx);
    }

    fn on_down(&mut self, _: &Down, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(7, cx);
    }

    fn on_prev_month(&mut self, _: &PrevMonth, _window: &mut Window, cx: &mut Context<Self>) {
        self.turn_months(-1, false, cx);
    }

    fn on_next_month(&mut self, _: &NextMonth, _window: &mut Window, cx: &mut Context<Self>) {
        self.turn_months(1, false, cx);
    }

    fn on_prev_year(&mut self, _: &PrevYear, _window: &mut Window, cx: &mut Context<Self>) {
        self.turn_months(-12, false, cx);
    }

    fn on_next_year(&mut self, _: &NextYear, _window: &mut Window, cx: &mut Context<Self>) {
        self.turn_months(12, false, cx);
    }

    fn on_first_day(&mut self, _: &FirstDay, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cursor) = self.cursor {
            self.cursor = Some(Day {
                year: cursor.year,
                month: cursor.month,
                day: 1,
            });
            cx.notify();
        }
    }

    fn on_last_day(&mut self, _: &LastDay, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cursor) = self.cursor {
            self.cursor = Some(Day {
                year: cursor.year,
                month: cursor.month,
                day: days_in_month(cursor.year, cursor.month),
            });
            cx.notify();
        }
    }

    fn on_pick(&mut self, _: &Pick, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cursor) = self.cursor {
            self.pick_day(cursor, cx);
        }
    }

    fn on_dismiss(&mut self, _: &Dismiss, _window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.emit(DatePickerEvent::Closed);
            cx.notify();
        }
    }

    fn on_next_focus(&mut self, _: &NextFocus, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.emit(DatePickerEvent::Closed);
            cx.notify();
        }
        window.focus_next(cx);
    }

    fn on_prev_focus(&mut self, _: &PrevFocus, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.open = false;
            cx.emit(DatePickerEvent::Closed);
            cx.notify();
        }
        window.focus_prev(cx);
    }

    fn click_field(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        window.focus(&self.focus_handle, cx);
        if self.open {
            self.open = false;
            cx.emit(DatePickerEvent::Closed);
        } else {
            self.open_instant = false;
            self.show_month();
        }
        cx.notify();
    }

    fn click_outside(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.open {
            return;
        }
        if let Some(popup) = self.popup_bounds
            && popup.contains(&event.position)
        {
            return;
        }
        self.open = false;
        cx.emit(DatePickerEvent::Closed);
        cx.notify();
    }

    fn click_prev(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.turn_months(-1, true, cx);
    }

    fn click_next(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.turn_months(1, true, cx);
    }

    fn click_today(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(today) = self.today {
            self.pick_day(today, cx);
        }
    }

    fn click_clear(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.clearable {
            return;
        }
        self.day = None;
        self.open = false;
        cx.emit(DatePickerEvent::Cleared);
        cx.notify();
    }

    /// The panel of one month, ready to stand under or above the field.
    fn render_month(&self, entity: EntityId, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let cursor = self.cursor.unwrap_or(Day {
            year: 2000,
            month: 1,
            day: 1,
        });
        let days = days_in_month(cursor.year, cursor.month) as usize;
        let offset = first_column(cursor.year, cursor.month, self.sunday_first);
        let rows = (offset + days).div_ceil(7);
        let weekdays = if self.sunday_first {
            WEEKDAYS_SUNDAY
        } else {
            WEEKDAYS_MONDAY
        };

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(HEADER_ROW + 4.0))
            .pl(px(6.0))
            .pb(px(4.0))
            .child(
                div()
                    .text_strong()
                    .text_color(colors.ink)
                    .child(cursor.month_title()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id(("date-prev", entity))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .rounded(px(CORNER_SMALL))
                            .cursor_pointer()
                            .hover(move |style| style.bg(colors.fill))
                            .active(move |style| style.bg(colors.btn_down))
                            .on_click(cx.listener(Self::click_prev))
                            .child(
                                svg()
                                    .data(icons::CHEVRON_LEFT)
                                    .flex_none()
                                    .size(px(16.0))
                                    .text_color(colors.soft),
                            ),
                    )
                    .child(
                        div()
                            .id(("date-next", entity))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .rounded(px(CORNER_SMALL))
                            .cursor_pointer()
                            .hover(move |style| style.bg(colors.fill))
                            .active(move |style| style.bg(colors.btn_down))
                            .on_click(cx.listener(Self::click_next))
                            .child(
                                svg()
                                    .data(icons::CHEVRON_RIGHT)
                                    .flex_none()
                                    .size(px(16.0))
                                    .text_color(colors.soft),
                            ),
                    ),
            );

        let weekday_row = div()
            .flex()
            .h(px(WEEKDAY_ROW))
            .children(weekdays.iter().map(|label| {
                div()
                    .flex_none()
                    .w(px(DAY_CELL_WIDTH))
                    .h(px(WEEKDAY_ROW))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(*label)
            }));

        let prev_month_days = if cursor.month == 1 {
            days_in_month(cursor.year - 1, 12)
        } else {
            days_in_month(cursor.year, cursor.month - 1)
        };
        let mut grid = div().flex().flex_col();
        for row in 0..rows {
            let mut cells = div().flex();
            for col in 0..7 {
                let index = row * 7 + col;
                let day_number = index as isize - offset as isize + 1;
                if day_number < 1 {
                    let shown = prev_month_days as isize + day_number;
                    cells = cells.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(DAY_CELL_WIDTH))
                            .h(px(DAY_CELL_HEIGHT))
                            .text_meta()
                            .text_color(colors.off)
                            .child(shown.to_string()),
                    );
                    continue;
                }
                if day_number > days as isize {
                    let shown = day_number - days as isize;
                    cells = cells.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(DAY_CELL_WIDTH))
                            .h(px(DAY_CELL_HEIGHT))
                            .text_meta()
                            .text_color(colors.off)
                            .child(shown.to_string()),
                    );
                    continue;
                }
                let date = Day {
                    year: cursor.year,
                    month: cursor.month,
                    day: day_number as u8,
                };
                let is_chosen = self.day == Some(date);
                let is_cursor = self.cursor == Some(date);
                let is_today = self.today == Some(date);
                let id = ElementId::from((
                    ElementId::from(("date-day", entity)),
                    day_number.to_string(),
                ));
                let mut cell = div()
                    .id(id)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(DAY_CELL_WIDTH))
                    .h(px(DAY_CELL_HEIGHT))
                    .rounded(px(CORNER_SMALL))
                    .text_meta()
                    .cursor_pointer();
                if is_today && !is_chosen {
                    cell = cell.border_1().border_color(colors.now);
                }
                if is_chosen {
                    cell = cell
                        .bg(colors.main)
                        .text_color(colors.on_main)
                        .font_weight(FontWeight::SEMIBOLD);
                } else {
                    if is_cursor {
                        cell = cell.bg(colors.pick);
                    }
                    cell = cell.text_color(colors.ink).hover(move |style| {
                        if is_cursor {
                            style
                        } else {
                            style.bg(colors.pick)
                        }
                    });
                }
                cells = cells.child(
                    cell.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.pick_day(date, cx);
                    }))
                    .child(day_number.to_string()),
                );
            }
            grid = grid.child(cells);
        }

        let mut footer = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(FOOTER_ROW))
            .child(
                Button::new(("date-today", entity), "Today")
                    .text()
                    .disabled(self.today.is_none())
                    .on_click(cx.listener(Self::click_today)),
            );
        if self.clearable {
            footer = footer.child(
                Button::new(("date-clear", entity), "Clear")
                    .text()
                    .on_click(cx.listener(Self::click_clear)),
            );
        }

        div()
            .id(("date-month", entity))
            .occlude()
            .flex()
            .flex_col()
            .w(px(POPUP_WIDTH))
            .p(px(POPUP_PAD))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.raise)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .child(header)
            .child(weekday_row)
            .child(
                Appear::new(
                    {
                        let base = ElementId::from(("date-days", entity));
                        ElementId::from((base, format!("{}-{}", cursor.year, cursor.month)))
                    },
                    grid,
                )
                .from(self.days_from)
                .distance(12.0)
                .duration(QUICK)
                .skip(self.days_skip),
            )
            .child(footer)
    }
}

impl Render for DatePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let focused = self.focus_handle.is_focused(window) && !self.disabled;
        let height = self.size.height();
        let entity = cx.entity_id();

        let label = match self.day {
            Some(day) => day.shown(),
            None => self.empty_label.to_string(),
        };
        let text_color = if self.disabled {
            colors.off
        } else if self.day.is_some() {
            colors.ink
        } else {
            colors.hint
        };

        let mut field = field_frame(cx, focused, self.disabled)
            .id(("date-field", entity))
            .relative()
            .w_full()
            .h(height)
            .justify_between();
        if !self.disabled {
            field = field.cursor(CursorStyle::PointingHand);
        }

        let weak = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, _window, cx| {
                weak.update(cx, |this, cx| {
                    if this.field_bounds != Some(bounds) {
                        this.field_bounds = Some(bounds);
                        if this.open {
                            cx.notify();
                        }
                    }
                })
                .ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .size_full();

        let mut root = div()
            .id(("date-picker", entity))
            .relative()
            .w_full()
            .track_focus(&self.focus_handle)
            .key_context(if self.open {
                "DatePickerOpen"
            } else {
                "DatePicker"
            })
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_clear))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_prev_month))
            .on_action(cx.listener(Self::on_next_month))
            .on_action(cx.listener(Self::on_prev_year))
            .on_action(cx.listener(Self::on_next_year))
            .on_action(cx.listener(Self::on_first_day))
            .on_action(cx.listener(Self::on_last_day))
            .on_action(cx.listener(Self::on_pick))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_next_focus))
            .on_action(cx.listener(Self::on_prev_focus))
            .on_mouse_down_out(cx.listener(Self::click_outside));
        if !self.disabled {
            root = root.child(
                field
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(text_color)
                            .child(label),
                    )
                    .child(
                        svg()
                            .data(icons::CALENDAR)
                            .flex_none()
                            .size(px(13.0))
                            .text_color(if self.disabled {
                                colors.off
                            } else {
                                colors.soft
                            }),
                    )
                    .on_click(cx.listener(Self::click_field)),
            );
        } else {
            root = root.child(
                field
                    .cursor(CursorStyle::Arrow)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(text_color)
                            .child(label),
                    )
                    .child(
                        svg()
                            .data(icons::CALENDAR)
                            .flex_none()
                            .size(px(13.0))
                            .text_color(colors.off),
                    ),
            );
        }
        root = root.child(measure);

        let mut month_leave = std::mem::take(&mut self.month);
        if self.open {
            if !month_leave.is_open() {
                if self.open_instant {
                    month_leave.skip_next_appear();
                }
                month_leave.show(());
            }
        } else if month_leave.is_open() {
            month_leave.close(cx);
        }
        self.open_instant = false;
        let mut side = Side::Below;
        if self.open || month_leave.is_leaving() {
            let panel_height = HEADER_ROW + 4.0 + WEEKDAY_ROW + FOOTER_ROW + 18.0;
            let cursor = self.cursor.unwrap_or(Day {
                year: 2000,
                month: 1,
                day: 1,
            });
            let days = days_in_month(cursor.year, cursor.month) as usize;
            let offset = first_column(cursor.year, cursor.month, self.sunday_first);
            let rows = (offset + days).div_ceil(7) as f32;
            let popup_height = panel_height + rows * DAY_CELL_HEIGHT;

            let (x_rel, y_rel) = if let Some(field_bounds) = self.field_bounds {
                let viewport = window.viewport_size();
                let mut popup_x = field_bounds.left();
                if popup_x + px(POPUP_WIDTH) > viewport.width {
                    popup_x = (viewport.width - px(POPUP_WIDTH)).max(px(0.0));
                }
                if popup_x < px(0.0) {
                    popup_x = px(0.0);
                }
                let below = field_bounds.bottom() + px(4.0);
                let above = field_bounds.top() - px(4.0) - px(popup_height);
                let popup_y = if below + px(popup_height) <= viewport.height {
                    below
                } else if above >= px(0.0) {
                    side = Side::Above;
                    above
                } else {
                    (px(0.0)).max((viewport.height - px(popup_height)).min(below))
                };
                let popup_y =
                    popup_y.clamp(px(0.0), (viewport.height - px(popup_height)).max(px(0.0)));
                let bounds = Bounds::new(
                    point(popup_x, popup_y),
                    size(px(POPUP_WIDTH), px(popup_height)),
                );
                if self.open {
                    self.popup_bounds = Some(bounds);
                }
                (
                    popup_x - field_bounds.left(),
                    popup_y - field_bounds.bottom(),
                )
            } else {
                if self.open {
                    self.popup_bounds = None;
                }
                (px(0.0), px(4.0))
            };

            let month = {
                let this = &*self;
                month_leave.draw(("date-month-leave", entity), side, |_, _| {
                    this.render_month(entity, cx)
                })
            };
            if let Some(month) = month {
                root = root.child(deferred(
                    anchored()
                        .anchor(Anchor::TopLeft)
                        .position(point(x_rel, y_rel))
                        .position_mode(AnchoredPositionMode::Local)
                        .snap_to_window()
                        .child(month),
                ));
            }
        } else {
            self.popup_bounds = None;
        }
        self.month = month_leave;

        root
    }
}

impl Focusable for DatePicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<DatePickerEvent> for DatePicker {}

/// Registers the date picker's key bindings (key contexts "DatePicker" and
/// "DatePickerOpen"). Call once at start-up.
pub(crate) fn bind_date_picker_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Open, Some("DatePicker")),
        KeyBinding::new("space", Open, Some("DatePicker")),
        KeyBinding::new("down", Open, Some("DatePicker")),
        KeyBinding::new("backspace", Clear, Some("DatePicker")),
        KeyBinding::new("delete", Clear, Some("DatePicker")),
        KeyBinding::new("left", Left, Some("DatePickerOpen")),
        KeyBinding::new("right", Right, Some("DatePickerOpen")),
        KeyBinding::new("up", Up, Some("DatePickerOpen")),
        KeyBinding::new("down", Down, Some("DatePickerOpen")),
        KeyBinding::new("pageup", PrevMonth, Some("DatePickerOpen")),
        KeyBinding::new("pagedown", NextMonth, Some("DatePickerOpen")),
        KeyBinding::new("shift-pageup", PrevYear, Some("DatePickerOpen")),
        KeyBinding::new("shift-pagedown", NextYear, Some("DatePickerOpen")),
        KeyBinding::new("home", FirstDay, Some("DatePickerOpen")),
        KeyBinding::new("end", LastDay, Some("DatePickerOpen")),
        KeyBinding::new("enter", Pick, Some("DatePickerOpen")),
        KeyBinding::new("escape", Dismiss, Some("DatePickerOpen")),
        KeyBinding::new("tab", NextFocus, Some("DatePickerOpen")),
        KeyBinding::new("shift-tab", PrevFocus, Some("DatePickerOpen")),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_day_of_the_week() {
        assert_eq!(parse_day("2026-12-20").unwrap().weekday_monday_zero(), 6);
        assert_eq!(parse_day("2024-02-29").unwrap().weekday_monday_zero(), 3);
        assert_eq!(parse_day("1970-01-01").unwrap().weekday_monday_zero(), 3);
        assert_eq!(parse_day("2000-01-01").unwrap().weekday_monday_zero(), 5);
    }

    #[test]
    fn knows_the_length_of_february() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
    }

    #[test]
    fn turns_a_month_from_january_31() {
        let jan31 = parse_day("2026-01-31").unwrap();
        assert_eq!(jan31.add_months(1), parse_day("2026-02-28").unwrap());
        let leap = parse_day("2024-01-31").unwrap();
        assert_eq!(leap.add_months(1), parse_day("2024-02-29").unwrap());
        let century = parse_day("2100-01-31").unwrap();
        assert_eq!(century.add_months(1), parse_day("2100-02-28").unwrap());
        assert_eq!(
            parse_day("2026-12-31").unwrap().add_months(1),
            parse_day("2027-01-31").unwrap()
        );
        assert_eq!(
            parse_day("2026-01-31").unwrap().add_months(-1),
            parse_day("2025-12-31").unwrap()
        );
    }

    #[test]
    fn moves_a_day_across_months_and_years() {
        assert_eq!(
            parse_day("2026-12-31").unwrap().add_days(1),
            parse_day("2027-01-01").unwrap()
        );
        assert_eq!(
            parse_day("2024-02-28").unwrap().add_days(1),
            parse_day("2024-02-29").unwrap()
        );
        assert_eq!(
            parse_day("2026-03-01").unwrap().add_days(-1),
            parse_day("2026-02-28").unwrap()
        );
    }

    #[test]
    fn reads_only_real_days() {
        assert_eq!(
            parse_day("2026-12-24").unwrap().iso(),
            "2026-12-24".to_string()
        );
        assert_eq!(
            parse_day("2026-12-24").unwrap().shown(),
            "Dec 24, 2026".to_string()
        );
        assert!(parse_day("2026-02-29").is_none());
        assert!(parse_day("2026-13-01").is_none());
        assert!(parse_day("24/12/2026").is_none());
        assert!(parse_day("").is_none());
    }

    #[test]
    fn puts_the_first_day_of_a_month_in_its_own_column() {
        // December 2026 starts on a Tuesday, wherever the keys are.
        for day in [1, 8, 15, 22, 23, 29, 31] {
            let keys = parse_day(&format!("2026-12-{day:02}")).unwrap();
            assert_eq!(first_column(keys.year, keys.month, false), 1);
            assert_eq!(first_column(keys.year, keys.month, true), 2);
        }
        // January 2027 starts on a Friday.
        for day in [1, 15, 31] {
            let keys = parse_day(&format!("2027-01-{day:02}")).unwrap();
            assert_eq!(first_column(keys.year, keys.month, false), 4);
            assert_eq!(first_column(keys.year, keys.month, true), 5);
        }
        // February 2024 starts on a Thursday.
        for day in [1, 10, 29] {
            let keys = parse_day(&format!("2024-02-{day:02}")).unwrap();
            assert_eq!(first_column(keys.year, keys.month, false), 3);
            assert_eq!(first_column(keys.year, keys.month, true), 4);
        }
        // February 2026 starts on a Sunday.
        for day in [1, 14, 28] {
            let keys = parse_day(&format!("2026-02-{day:02}")).unwrap();
            assert_eq!(first_column(keys.year, keys.month, false), 6);
            assert_eq!(first_column(keys.year, keys.month, true), 0);
        }
    }
}
