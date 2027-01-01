//! What opens under a filter: its values to tick, or a calendar for a span of days.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use gpui::{App, Div, SharedString, Window, div, prelude::*, px};

use crate::cloud_time::{LocalDay, day_number};

use super::{
    amount::count,
    filter::{DaySpan, Filter, FilterValue, Picked, SpanChoice},
    month::{Month, MonthClick, turned},
    popup::popup_frame,
    tick::{popup_line, tick_mark},
    when::When,
};

/// How high the values grow before they scroll.
const VALUES_HEIGHT: f32 = 394.0;

/// What was clicked in the open part.
#[derive(Clone, Debug)]
pub enum MenuClick {
    /// The value at this place.
    Value(usize),
    /// A span that has a name.
    Days(DaySpan),
    /// Something in the calendar.
    Month(MonthClick),
}

/// Takes a click in the open part.
pub type TakeClick = Rc<dyn Fn(MenuClick, &mut Window, &mut App)>;

/// The filter that is open.
pub struct OpenFilter {
    pub key: SharedString,
    /// The values of the list, once they were read.
    pub values: Option<Vec<FilterValue>>,
    /// The value the keys are on.
    pub lit: Option<usize>,
    spans: Option<Vec<SpanChoice>>,
    today: LocalDay,
    shown: LocalDay,
    /// The days marked in the calendar: while there is only a first one, the last one is
    /// still to be clicked.
    from: Option<LocalDay>,
    to: Option<LocalDay>,
}

impl OpenFilter {
    /// Opens `filter`, with the calendar at the days it is set to.
    pub fn new(filter: &Filter, days: Option<&DaySpan>) -> Self {
        let today = When::now().day();
        let days = days.filter(|days| days.words.is_none());
        Self {
            key: filter.key.clone(),
            values: None,
            lit: None,
            spans: filter.spans.clone(),
            today,
            shown: days.map_or(today, |days| days.to),
            from: days.map(|days| days.from),
            to: days.map(|days| days.to),
        }
    }

    /// The open part, or nothing while its values are still read and when there are none.
    pub fn draw(&self, picked: Option<&Picked>, click: TakeClick, cx: &App) -> Option<Div> {
        match (&self.spans, &self.values) {
            (Some(spans), _) => Some(self.days(spans, picked, click, cx)),
            (None, Some(values)) if !values.is_empty() => {
                Some(self.ticks(values, picked, click, cx))
            }
            (None, _) => None,
        }
    }

    fn ticks(
        &self,
        values: &[FilterValue],
        picked: Option<&Picked>,
        click: TakeClick,
        cx: &App,
    ) -> Div {
        let colors = cx.theme().colors;
        let rows = values.iter().enumerate().map(|(at, value)| {
            let click = click.clone();
            let ticked = matches!(picked, Some(Picked::Values(on)) if is_on(on, value));
            popup_line(("value", at), self.lit == Some(at), cx)
                .on_click(move |_, window, cx| click(MenuClick::Value(at), window, cx))
                .child(tick_mark(ticked, cx))
                .child(div().flex_1().child(value.words.clone()))
                .child(
                    div()
                        .ml(px(22.0))
                        .text_color(colors.soft)
                        .child(count(value.count)),
                )
        });
        let rows: Vec<_> = rows.collect();
        popup_frame(cx).p(px(4.0)).child(
            div()
                .id("values")
                .flex()
                .flex_col()
                .max_h(px(VALUES_HEIGHT))
                .overflow_y_scroll()
                .children(rows),
        )
    }

    fn days(
        &self,
        spans: &[SpanChoice],
        picked: Option<&Picked>,
        click: TakeClick,
        cx: &App,
    ) -> Div {
        let colors = cx.theme().colors;
        let now = match picked {
            Some(Picked::Days(days)) => days.words.as_ref(),
            _ => None,
        };
        let today = self.today;
        let names = spans.iter().enumerate().map(|(at, span)| {
            let (days, click) = (span.on(today), click.clone());
            popup_line(("span", at), false, cx)
                .when(now == Some(&span.words), |this| this.bg(colors.pick))
                .on_click(move |_, window, cx| {
                    click(MenuClick::Days(days.clone()), window, cx);
                })
                .child(span.words.clone())
        });
        let names: Vec<_> = names.collect();
        let month = Month {
            shown: self.shown,
            from: self.from,
            to: self.to,
            today,
        };
        let month = month.draw(
            move |clicked, window, cx| click(MenuClick::Month(clicked), window, cx),
            cx,
        );
        popup_frame(cx)
            .flex()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(126.0))
                    .px(px(6.0))
                    .py(px(8.0))
                    .border_r_1()
                    .border_color(colors.line)
                    .children(names),
            )
            .child(month)
    }
}

impl OpenFilter {
    /// What the filter is set to once the value at `at` is ticked, or its tick is taken away.
    pub fn ticked(&self, at: usize, picked: Option<&Picked>) -> Option<Picked> {
        let values = self.values.as_deref().unwrap_or_default();
        let mut on = match picked {
            Some(Picked::Values(on)) => on.clone(),
            _ => Vec::new(),
        };
        let clicked = values.get(at)?;
        if is_on(&on, clicked) {
            on.retain(|value| value.key != clicked.key);
        } else {
            on.push(clicked.clone());
        }
        on.sort_by_key(|on| values.iter().position(|value| value.key == on.key));
        (!on.is_empty()).then_some(Picked::Values(on))
    }

    /// Moves the value the keys are on.
    pub fn move_lit(&mut self, down: bool) {
        let last = self.values.as_ref().map_or(0, Vec::len).saturating_sub(1);
        self.lit = Some(match (self.lit, down) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
        });
    }

    /// Turns the calendar, or takes a day. The second day gives the span between both.
    pub fn calendar(&mut self, click: MonthClick) -> Option<DaySpan> {
        let day = match click {
            MonthClick::Turn(forward) => {
                self.shown = turned(self.shown, forward);
                return None;
            }
            MonthClick::Day(day) => day,
        };
        let Some(first) = self.from.filter(|_| self.to.is_none()) else {
            self.from = Some(day);
            self.to = None;
            return None;
        };
        let (from, to) = match day_number(day) < day_number(first) {
            true => (day, first),
            false => (first, day),
        };
        let words = None;
        Some(DaySpan { from, to, words })
    }
}

fn is_on(on: &[FilterValue], value: &FilterValue) -> bool {
    on.iter().any(|on| on.key == value.key)
}
