//! What Insights looks at: messages, cost or calls, and the days.

use blank_protocol::whatsapp::{InsightsOf, Stretch};
use blank_ui::{PickChoice, Segmented, SegmentedEvent};
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, IntoElement, Render, Subscription, Window, div,
    prelude::*, px,
};

use crate::{
    cloud_time::{LocalDay, day_number},
    whatsapp::{
        InsightsPart,
        parts::{
            DaySpan, Filter, FilterEvent, FilterRow, Picked, SpanChoice, When, day_written,
            month::days_after,
        },
    },
};

const PARTS: [(InsightsPart, &str); 3] = [
    (InsightsPart::Messages, "Messages"),
    (InsightsPart::Cost, "Cost"),
    (InsightsPart::Calls, "Calls"),
];

/// The filter for the days.
const DATE: &str = "day";

/// How long Meta keeps its figures, in days, and how many days still stand one by one.
const KEPT: i64 = 365;
const DAY_BY_DAY: i64 = 93;

/// What [`Choices`] tells its owner.
pub(super) enum ChoicesEvent {
    /// Another part is shown.
    Part(InsightsPart),
    /// Other figures are wanted: read them.
    Changed,
}

/// The line over the figures.
pub(super) struct Choices {
    parts: Entity<Segmented>,
    dates: Entity<FilterRow>,
    _heard: [Subscription; 2],
}

impl Choices {
    pub(super) fn new(part: InsightsPart, cx: &mut Context<Self>) -> Self {
        let parts = cx.new(|cx| {
            let choices = PARTS.map(|(_, name)| PickChoice::new(name, name));
            let parts = Segmented::new(cx).like_field();
            parts
                .with_choices(choices.to_vec())
                .with_chosen(name_of(part))
        });
        let dates = cx.new(|cx| {
            let date = Filter::values(DATE, "Date").spans(spans());
            FilterRow::new(vec![date], cx).without_clear()
        });
        let heard = [
            cx.subscribe(&parts, |_, _, SegmentedEvent::Picked(name), cx| {
                if let Some((part, _)) = PARTS.iter().find(|(_, known)| *known == name.as_ref()) {
                    cx.emit(ChoicesEvent::Part(*part));
                }
            }),
            cx.subscribe(&dates, |_, _, event, cx| {
                if *event == FilterEvent::Changed {
                    cx.emit(ChoicesEvent::Changed);
                }
            }),
        ];
        let mut this = Self {
            parts,
            dates,
            _heard: heard,
        };
        this.reset(part, cx);
        this
    }

    /// Shows a part from its start: the last 30 days.
    pub(super) fn reset(&mut self, part: InsightsPart, cx: &mut Context<Self>) {
        let name = name_of(part).into();
        self.parts
            .update(cx, |parts, cx| parts.set_chosen(Some(name), cx));
        let month = last_30_days().on(When::now().day());
        self.dates.update(cx, |dates, cx| {
            dates.set_all(vec![(DATE.into(), Picked::Days(month))], cx);
        });
    }

    /// The days that are picked. A span with a name ends today, also when another day has begun
    /// since it was picked.
    fn picked(&self, cx: &App) -> Option<DaySpan> {
        let picked = self.dates.read(cx).days(DATE)?;
        let named = spans()
            .into_iter()
            .find(|span| Some(&span.words) == picked.words.as_ref());
        Some(named.map_or_else(|| picked.clone(), |span| span.on(When::now().day())))
    }

    /// What to ask the workspace, when its figures begin on `first_day`. Without days that are
    /// picked it is everything there is. A long time is put together by months.
    pub(super) fn asked(&self, first_day: Option<LocalDay>, cx: &App) -> InsightsOf {
        let today = When::now().day();
        let (from, to) = match self.picked(cx) {
            Some(days) => (days.from, days.to),
            None => (DaySpan::EVER, today),
        };
        let begins = first_day.unwrap_or_else(|| days_after(today, 1 - KEPT));
        let (from, to) = (from.max(begins), to.min(today));
        let days = day_number(to) - day_number(from) + 1;
        InsightsOf {
            from: day_written(from),
            to: day_written(to),
            number: None,
            country: None,
            by: if days > DAY_BY_DAY {
                Stretch::Month
            } else {
                Stretch::Day
            },
            each: false,
        }
    }
}

fn last_30_days() -> SpanChoice {
    SpanChoice::last("Last 30 days", 30)
}

fn spans() -> Vec<SpanChoice> {
    vec![
        SpanChoice::last("Last 7 days", 7),
        last_30_days(),
        SpanChoice::last("Last 90 days", 90),
        SpanChoice::last("Last 12 months", KEPT),
    ]
}

fn name_of(part: InsightsPart) -> &'static str {
    let named = PARTS.iter().find(|(known, _)| *known == part);
    named.map_or("", |(_, name)| name)
}

impl EventEmitter<ChoicesEvent> for Choices {}

impl Render for Choices {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(8.0))
            .h(px(40.0))
            .pt(px(8.0))
            .pl(px(26.0))
            .pr(px(20.0))
            .child(self.parts.clone())
            .child(self.dates.clone())
    }
}
