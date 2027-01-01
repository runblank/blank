//! One month of a calendar, in which a span of days is picked.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use gpui::{App, Div, FontWeight, Stateful, Window, div, prelude::*, px};

use crate::{
    cloud_time::{LocalDay, day_number, month_name},
    days::{Day, day_from_days, shift_month_to},
};

/// The weekdays over a month, Monday first.
const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

/// The day `days` days after `day`, or before it.
pub fn days_after(day: LocalDay, days: i64) -> LocalDay {
    local(day_from_days(day_number(day) + days))
}

/// The first day of the month before the one of `day`, or after it.
pub fn turned(day: LocalDay, forward: bool) -> LocalDay {
    let from = Day {
        year: day.year,
        month: day.month,
        day: 1,
    };
    local(shift_month_to(from, if forward { 1 } else { -1 }, 1))
}

fn local(day: Day) -> LocalDay {
    LocalDay {
        year: day.year,
        month: day.month,
        day: day.day,
    }
}

/// What was clicked in a [`Month`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonthClick {
    Day(LocalDay),
    /// The arrow to the month after (`true`) or before.
    Turn(bool),
}

/// The month to draw and the days marked in it.
#[derive(Clone, Copy, Debug)]
pub struct Month {
    /// Any day of the month.
    pub shown: LocalDay,
    /// The first day picked.
    pub from: Option<LocalDay>,
    /// The last day picked. The days between both are marked too.
    pub to: Option<LocalDay>,
    pub today: LocalDay,
}

impl Month {
    /// Draws six weeks, so that the calendar keeps its height when it is turned.
    pub fn draw(
        self,
        click: impl Fn(MonthClick, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let click = Rc::new(click);
        let first = LocalDay {
            day: 1,
            ..self.shown
        };
        // 1970 began on a Thursday, the fourth day of a week that begins on Monday.
        let before = (day_number(first) + 3).rem_euclid(7);
        let arrow = |id: &'static str, icon: &'static [u8], forward: bool| {
            let click = click.clone();
            Button::new(id, "")
                .quiet()
                .icon_only(icon)
                .on_click(move |_, window, cx| click(MonthClick::Turn(forward), window, cx))
        };
        let title = format!("{} {}", month_name(first.month), first.year);
        let head = div()
            .flex()
            .items_center()
            .h(px(30.0))
            .pl(px(7.0))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(arrow("month-before", icons::CHEVRON_LEFT, false))
            .child(arrow("month-after", icons::CHEVRON_RIGHT, true));
        let soft = cx.theme().colors.soft;
        let names = WEEKDAYS.map(|name| day_box().text_color(soft).child(name));
        let weeks = (0..6).map(|week| {
            div().flex().children((0..7).map(|weekday| {
                let day = days_after(first, week * 7 + weekday - before);
                let click = click.clone();
                self.day(day, cx)
                    .on_click(move |_, window, cx| click(MonthClick::Day(day), window, cx))
            }))
        });
        div()
            .flex()
            .flex_col()
            .px(px(10.0))
            .pt(px(8.0))
            .pb(px(10.0))
            .text_body()
            .child(head)
            .child(div().flex().children(names))
            .children(weeks)
    }

    fn day(&self, day: LocalDay, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let count = day_number(day);
        let end = self.from == Some(day) || self.to == Some(day);
        let inside = self.from.is_some_and(|from| count > day_number(from))
            && self.to.is_some_and(|to| count < day_number(to));
        let other_month = day.month != self.shown.month;
        day_box()
            .id(("day", count.unsigned_abs()))
            .cursor_pointer()
            .text_color(if other_month { colors.off } else { colors.ink })
            .when(!inside, |this| this.rounded(px(5.0)))
            .when(day == self.today && !end, |this| {
                this.border_1().border_color(colors.ink)
            })
            .when(inside, |this| this.bg(colors.pick))
            .when(end, |this| {
                this.bg(colors.main)
                    .text_color(colors.on_main)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!end && !inside, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .child(day.day.to_string())
    }
}

fn day_box() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(30.0))
        .h(px(27.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_months_go_over_the_end_of_a_year() {
        let day = |year, month, day| LocalDay { year, month, day };
        assert_eq!(turned(day(2026, 12, 31), true), day(2027, 1, 1));
        assert_eq!(turned(day(2027, 1, 5), false), day(2026, 12, 1));
        assert_eq!(days_after(day(2027, 1, 2), -6), day(2026, 12, 27));
        assert_eq!(days_after(day(2028, 2, 28), 1), day(2028, 2, 29));
    }
}
