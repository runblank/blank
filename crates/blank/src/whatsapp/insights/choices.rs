//! What Insights looks at: messages, cost or calls, of one number or all, with people of one
//! country or all, and the days.

use blank_protocol::whatsapp::{InsightsOf, Stretch};
use blank_ui::{PickChoice, PickList, PickListEvent, Segmented, SegmentedEvent};
use blank_whatsapp::country_name;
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

/// How wide the choices of the number and the country are.
const CHOICE_WIDTH: f32 = 150.0;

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
    number: Entity<PickList>,
    country: Entity<PickList>,
    dates: Entity<FilterRow>,
    _heard: [Subscription; 4],
}

impl Choices {
    pub(super) fn new(part: InsightsPart, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parts = cx.new(|cx| {
            let choices = PARTS.map(|(_, name)| PickChoice::new(name, name));
            let parts = Segmented::new(cx).like_field();
            parts
                .with_choices(choices.to_vec())
                .with_chosen(name_of(part))
        });
        let mut list = |all: &'static str| {
            cx.new(|cx| {
                let list = PickList::new(window, cx)
                    .with_no_none()
                    .with_room_for_words();
                list.with_choices(vec![PickChoice::new("", all)])
                    .with_chosen("")
            })
        };
        let (number, country) = (list("All numbers"), list("All countries"));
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
            cx.subscribe(&number, Self::take),
            cx.subscribe(&country, Self::take),
            cx.subscribe(&dates, |_, _, event, cx| {
                if *event == FilterEvent::Changed {
                    cx.emit(ChoicesEvent::Changed);
                }
            }),
        ];
        let mut this = Self {
            parts,
            number,
            country,
            dates,
            _heard: heard,
        };
        this.reset(part, cx);
        this
    }

    /// Shows a part from its start: all numbers and countries, in the last 30 days.
    pub(super) fn reset(&mut self, part: InsightsPart, cx: &mut Context<Self>) {
        let name = name_of(part).into();
        self.parts
            .update(cx, |parts, cx| parts.set_chosen(Some(name), cx));
        for list in [&self.number, &self.country] {
            list.update(cx, |list, cx| list.set_chosen(Some("".into()), cx));
        }
        let month = last_30_days().on(When::now().day());
        self.dates.update(cx, |dates, cx| {
            dates.set_all(vec![(DATE.into(), Picked::Days(month))], cx);
        });
    }

    fn take(&mut self, list: Entity<PickList>, event: &PickListEvent, cx: &mut Context<Self>) {
        if let PickListEvent::Picked(key @ Some(_)) = event {
            list.update(cx, |list, cx| list.set_chosen(key.clone(), cx));
            cx.emit(ChoicesEvent::Changed);
        }
    }

    /// Offers the numbers the person sees.
    pub(super) fn set_numbers(&mut self, names: &[String], cx: &mut Context<Self>) {
        let names = names
            .iter()
            .map(|name| PickChoice::new(name.clone(), name.clone()));
        offer(&self.number, "All numbers", names, cx);
    }

    /// Offers the countries there are figures for.
    pub(super) fn set_countries(&mut self, codes: &[String], cx: &mut Context<Self>) {
        let countries = codes.iter().map(|code| {
            let name = country_name(code).map_or_else(|| code.clone(), str::to_string);
            PickChoice::new(code.clone(), name)
        });
        let mut countries: Vec<PickChoice> = countries.collect();
        countries.sort_by(|one, other| one.label.cmp(&other.label));
        offer(&self.country, "All countries", countries, cx);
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
        let chosen = |list: &Entity<PickList>| {
            let key = list.read(cx).chosen().filter(|key| !key.is_empty());
            key.map(str::to_string)
        };
        InsightsOf {
            from: day_written(from),
            to: day_written(to),
            number: chosen(&self.number),
            country: chosen(&self.country),
            by: if days > DAY_BY_DAY {
                Stretch::Month
            } else {
                Stretch::Day
            },
            each: false,
        }
    }

    /// Whether the days that are picked begin before the figures do, because Meta had forgotten
    /// what was before.
    pub(super) fn begins_before(&self, first_day: LocalDay, cx: &App) -> bool {
        let kept = days_after(When::now().day(), 1 - KEPT);
        let from = self.picked(cx).map(|days| days.from);
        from.is_some_and(|from| from < first_day && from < kept)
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

/// Gives a list its choices after the one for all. What was chosen and is gone is all again.
fn offer(
    list: &Entity<PickList>,
    all: &'static str,
    choices: impl IntoIterator<Item = PickChoice>,
    cx: &mut Context<Choices>,
) {
    let all = PickChoice::new("", all);
    let choices: Vec<PickChoice> = std::iter::once(all).chain(choices).collect();
    let chosen = list.read(cx).chosen().unwrap_or_default();
    let gone = !choices.iter().any(|choice| choice.key == chosen);
    list.update(cx, |list, cx| {
        list.set_choices(choices, cx);
        if gone {
            list.set_chosen(Some("".into()), cx);
        }
    });
    if gone {
        cx.emit(ChoicesEvent::Changed);
    }
}

impl EventEmitter<ChoicesEvent> for Choices {}

impl Render for Choices {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let choice = |list: &Entity<PickList>| {
            let room = div().flex_none().w(px(CHOICE_WIDTH));
            room.child(list.clone())
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_start()
            .gap(px(8.0))
            .min_h(px(40.0))
            .pt(px(8.0))
            .pb(px(4.0))
            .pl(px(26.0))
            .pr(px(20.0))
            .child(self.parts.clone())
            .child(choice(&self.number))
            .child(choice(&self.country))
            .child(self.dates.clone())
    }
}
