//! One month that stands open, to pick a day from that has not passed.

use blank_theme::ActiveTheme;
use gpui::{
    Context, Div, ElementId, EventEmitter, FocusHandle, Focusable, FontWeight, Render,
    SharedString, Window, div, prelude::*, px,
};

use crate::{
    Button, TextStyles,
    date_picker::{
        Day, Down, FirstDay, LastDay, Left, NextFocus, NextMonth, NextYear, Pick, PrevFocus,
        PrevMonth, PrevYear, Right, Up, days_in_month, first_column,
    },
    icons,
    motion::{Appear, QUICK, Side},
};

const WEEKDAYS: [&str; 7] = ["S", "M", "T", "W", "T", "F", "S"];
const DAY_WIDTH: f32 = 30.0;
const DAY_HEIGHT: f32 = 27.0;
const HEADER: f32 = 30.0;

/// What a [`Calendar`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarEvent {
    /// Another day is picked.
    Picked,
    /// Enter was pressed on the picked day.
    Entered,
}

/// A month with one day picked in it. The arrow keys move the picked day, and a day that has
/// passed can't be picked.
pub struct Calendar {
    focus_handle: FocusHandle,
    today: Day,
    day: Day,
    /// The first day of the month that is shown.
    shown: Day,
    from: Side,
    still: bool,
}

impl Calendar {
    /// The month of `day`, which is picked. A day is its year, month and number.
    pub fn new(day: (i32, u8, u8), today: (i32, u8, u8), cx: &mut Context<Self>) -> Self {
        let read = |(year, month, day): (i32, u8, u8)| {
            Day::clamped(i64::from(year), i64::from(month), i64::from(day))
        };
        let day = read(day);
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            today: read(today),
            day,
            shown: Day { day: 1, ..day },
            from: Side::Right,
            still: true,
        }
    }

    /// The picked day.
    pub fn day(&self) -> (i32, u8, u8) {
        let Day { year, month, day } = self.day;
        (year, month, day)
    }

    /// Picks `day`, or today when that has passed, and shows its month.
    fn pick(&mut self, day: Day, cx: &mut Context<Self>) {
        let day = day.max(self.today);
        self.shown = Day { day: 1, ..day };
        self.still = true;
        if self.day != day {
            self.day = day;
            cx.emit(CalendarEvent::Picked);
        }
        cx.notify();
    }

    /// Shows the month after this one, or the one before, and leaves the picked day.
    fn turn(&mut self, months: i32, cx: &mut Context<Self>) {
        self.shown = self.shown.add_months(months);
        self.from = if months < 0 { Side::Left } else { Side::Right };
        self.still = false;
        cx.notify();
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let arrow = |id: &'static str, icon: &'static [u8], months: i32| {
            Button::new(id, "")
                .quiet()
                .icon_only(icon)
                .on_click(cx.listener(move |this, _, _, cx| this.turn(months, cx)))
        };
        div()
            .flex()
            .items_center()
            .h(px(HEADER))
            .pl(px(7.0))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.shown.month_title()),
            )
            .child(arrow("calendar-before", icons::CHEVRON_LEFT, -1))
            .child(arrow("calendar-after", icons::CHEVRON_RIGHT, 1))
    }

    fn days(&self, cx: &mut Context<Self>) -> Div {
        let Day { year, month, .. } = self.shown;
        let before = first_column(year, month, true);
        let empty = (0..before).map(|_| cell().into_any_element());
        let days = (1..=days_in_month(year, month)).map(|day| {
            let day = Day { year, month, day };
            self.day_cell(day, cx).into_any_element()
        });
        div()
            .flex()
            .flex_wrap()
            .children(empty.collect::<Vec<_>>())
            .children(days.collect::<Vec<_>>())
    }

    fn day_cell(&self, day: Day, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors;
        let picked = day == self.day;
        let passed = day < self.today;
        cell()
            .id(("calendar-day", usize::from(day.day)))
            .rounded(px(5.0))
            .when(day == self.today && !picked, |this| {
                this.border_1().border_color(colors.ink)
            })
            .when(passed && !picked, |this| this.text_color(colors.off))
            .when(picked, |this| {
                this.bg(colors.main)
                    .text_color(colors.on_main)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!passed && !picked, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .when(!passed, |this| {
                this.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(day, cx)))
            })
            .child(day.day.to_string())
    }
}

fn cell() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(DAY_WIDTH))
        .h(px(DAY_HEIGHT))
}

impl EventEmitter<CalendarEvent> for Calendar {}

impl Focusable for Calendar {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Calendar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let last = days_in_month(self.day.year, self.day.month);
        let names = WEEKDAYS.map(|name| cell().text_color(colors.soft).child(name));
        let month = ElementId::from(SharedString::from(self.shown.iso()));
        // The same keys as in the month of a date field, each moving the picked day.
        let keys = div()
            .track_focus(&self.focus_handle)
            .key_context("DatePickerOpen");
        let keys = keys
            .on_action(cx.listener(|this, _: &Left, _, cx| this.pick(this.day.add_days(-1), cx)))
            .on_action(cx.listener(|this, _: &Right, _, cx| this.pick(this.day.add_days(1), cx)))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.pick(this.day.add_days(-7), cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.pick(this.day.add_days(7), cx)))
            .on_action(cx.listener(|this, _: &PrevMonth, _, cx| {
                this.pick(this.day.add_months(-1), cx);
            }))
            .on_action(cx.listener(|this, _: &NextMonth, _, cx| {
                this.pick(this.day.add_months(1), cx);
            }))
            .on_action(cx.listener(|this, _: &PrevYear, _, cx| {
                this.pick(this.day.add_months(-12), cx);
            }))
            .on_action(cx.listener(|this, _: &NextYear, _, cx| {
                this.pick(this.day.add_months(12), cx);
            }))
            .on_action(cx.listener(|this, _: &FirstDay, _, cx| {
                this.pick(Day { day: 1, ..this.day }, cx);
            }))
            .on_action(cx.listener(move |this, _: &LastDay, _, cx| {
                this.pick(
                    Day {
                        day: last,
                        ..this.day
                    },
                    cx,
                );
            }))
            .on_action(cx.listener(|_, _: &Pick, _, cx| cx.emit(CalendarEvent::Entered)))
            .on_action(|_: &NextFocus, window, cx| window.focus_next(cx))
            .on_action(|_: &PrevFocus, window, cx| window.focus_prev(cx));
        keys.flex()
            .flex_col()
            .text_body()
            .text_color(colors.ink)
            .child(self.header(cx))
            .child(div().flex().children(names))
            .child(
                Appear::new(month, self.days(cx))
                    .from(self.from)
                    .distance(12.0)
                    .duration(QUICK)
                    .skip(self.still),
            )
    }
}
