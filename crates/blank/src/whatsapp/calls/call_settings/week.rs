//! When people can call: the days of the week, and the days that differ.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CORNER_SMALL};
use blank_whatsapp::{
    Weekday,
    rules::numbers::{MOST_SPECIAL_DAYS, wrong_times},
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, SharedString, Window, div, prelude::*,
    px, svg,
};

use super::{
    CHOICE, CallSettings, FIELD,
    choices::{Of, Pick},
    draft::{Day, Draft, Part},
    explained, mistake, row,
};
use crate::{
    cloud_time::{LocalDay, full_date_text},
    whatsapp::parts::{When, day_read, month::days_after, tick_mark},
};

/// How wide the field for a time is, "to" between two of them, and the button behind them.
const TIME: f32 = 104.0;
const TO: f32 = 18.0;
const BUTTON: f32 = 24.0;
const GAP: f32 = 8.0;

/// The days of a list under a setting.
fn days() -> Div {
    div().flex().flex_col().gap(px(5.0)).pb(px(14.0))
}

/// One line of it, which begins with what it is about.
fn line(name: impl IntoElement) -> Div {
    let name = div().flex_1().min_w_0().child(name);
    let line = div().flex().items_center().gap(px(GAP)).min_h(px(FIELD));
    line.text_body().child(name)
}

/// A small button with only an icon, at the end of a line.
fn end_button(
    id: impl Into<ElementId>,
    icon: &'static [u8],
    cx: &App,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(BUTTON))
        .rounded(px(CORNER_SMALL))
        .cursor_pointer()
        .hover(move |style| style.bg(colors.fill))
        .on_click(click)
        .child(svg().data(icon).size(px(16.0)).text_color(colors.soft))
        .into_any_element()
}

impl CallSettings {
    /// One time of a day: from, to and the button behind them.
    fn time(
        &mut self,
        of: &Of,
        place: usize,
        button: AnyElement,
        draft: &Draft,
        (window, cx): (&mut Window, &mut Context<Self>),
    ) -> Vec<AnyElement> {
        let mut pick = |ends| {
            let of = of.clone();
            let pick = Pick::Time { of, place, ends };
            self.pick(pick, TIME, draft, window, cx).into_any_element()
        };
        let (from, to) = (pick(false), pick(true));
        let soft = cx.theme().colors.soft;
        let between = div().flex_none().w(px(TO)).text_color(soft).child("to");
        vec![from, between.into_any_element(), to, button]
    }

    /// The times of an open day under its name, each in a line, and what is wrong with them.
    /// `first` is the button behind the first one.
    fn times(
        &mut self,
        of: &Of,
        day: &Day,
        (name, first): (AnyElement, AnyElement),
        draft: &Draft,
        (window, cx): (&mut Window, &mut Context<Self>),
    ) -> Div {
        let times = self.time(of, 0, first, draft, (window, cx));
        let mut lines = div().flex().flex_col().gap(px(4.0));
        lines = lines.child(line(name).children(times));
        for place in 1..day.times.len() {
            let about = of.clone();
            let remove = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                let part = about.part();
                this.change(part, cx, |draft| {
                    if let Some(day) = draft.day_mut(&about) {
                        day.times.truncate(place);
                    }
                });
            });
            let id = SharedString::from(format!("remove-time-{of:?}-{place}"));
            let remove = end_button(id, icons::X, cx, remove);
            let times = self.time(of, place, remove, draft, (window, cx));
            lines = lines.child(line(div()).children(times));
        }
        let wrong = wrong_times(&day.times).map(|why| {
            let wrong = mistake(why, cx).mb(px(4.0)).text_right();
            wrong.pr(px(BUTTON + GAP))
        });
        lines.children(wrong)
    }

    /// When people can call, with the days of the week when there are hours.
    pub(super) fn week(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let choice = self.pick(Pick::Hours, CHOICE, draft, window, cx);
        let mut rows = vec![row("When people can call", choice, cx).into_any_element()];
        rows.extend(self.refusal(Part::Hours, cx).map(Div::into_any_element));
        if draft.any_time {
            return rows;
        }
        let mut week = days().pt(px(2.0));
        for (place, (weekday, day)) in Weekday::ALL.into_iter().zip(&draft.week).enumerate() {
            let turn = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.change(Part::Hours, cx, |draft| draft.turn_day(place));
            });
            let name = div()
                .id(("weekday", place))
                .flex()
                .items_center()
                .gap(px(9.0))
                .cursor_pointer()
                .on_click(turn)
                .child(tick_mark(day.open, cx))
                .child(weekday.name());
            // The name is as wide as it is, so that only it is clicked.
            let name = div().flex().child(name).into_any_element();
            if !day.open {
                let soft = cx.theme().colors.soft;
                let room = 2.0 * TIME + TO + BUTTON + 3.0 * GAP;
                let closed = div().flex_none().w(px(room)).text_color(soft);
                week = week.child(line(name).child(closed.child("Closed")));
                continue;
            }
            let more = match day.times.len() {
                1 => {
                    let add = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                        this.change(Part::Hours, cx, |draft| draft.week[place].add_time());
                    });
                    end_button(("add-time", place), icons::PLUS, cx, add)
                }
                _ => div().flex_none().w(px(BUTTON)).into_any_element(),
            };
            let of = Of::Week(place);
            week = week.child(self.times(&of, day, (name, more), draft, (window, cx)));
        }
        rows.push(week.into_any_element());
        rows
    }

    /// The days that differ from the week.
    pub(super) fn special_days(
        &mut self,
        draft: &Draft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !draft.has_special_days {
            return Vec::new();
        }
        let full = draft.special_days.len() >= MOST_SPECIAL_DAYS;
        let under = full.then(|| format!("Meta allows up to {MOST_SPECIAL_DAYS} days.").into());
        let add = Button::new("add-special-day", "Add a day")
            .plain()
            .disabled(full)
            .on_click(cx.listener(|this, click, window, cx| this.ask_for_day(click, window, cx)));
        let add = div().relative().flex_none().child(add);
        let add = add.child(self.calendar.clone());
        let mut rows = vec![explained("Special days", under, add, cx).into_any_element()];
        rows.extend(
            self.refusal(Part::SpecialDays, cx)
                .map(Div::into_any_element),
        );
        let mut list = days();
        for special in &draft.special_days {
            let day = special.day.clone();
            let remove = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                this.change(Part::SpecialDays, cx, |draft| {
                    draft.special_days.retain(|special| special.day != day);
                });
            });
            let id = SharedString::from(format!("remove-{}", special.day));
            let remove = end_button(id, icons::X, cx, remove);
            let name = day_read(&special.day).map_or_else(|| special.day.clone(), full_date_text);
            let name = div().text_strong().child(name).into_any_element();
            let of = Of::Special(special.day.clone());
            list = list.child(match special.hours.open {
                true => self.times(&of, &special.hours, (name, remove), draft, (window, cx)),
                false => {
                    let pick = Pick::SpecialDay(special.day.clone());
                    let width = 2.0 * TIME + TO + 2.0 * GAP;
                    let closed = self.pick(pick, width, draft, window, cx);
                    line(name).child(closed).child(remove)
                }
            });
        }
        if !draft.special_days.is_empty() {
            rows.push(list.into_any_element());
        }
        rows
    }

    /// Opens the calendar at tomorrow. Days that are over or already in the list can't be
    /// chosen.
    fn ask_for_day(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.iter().flat_map(|draft| &draft.special_days);
        let taken: Vec<LocalDay> = draft.filter_map(|special| day_read(&special.day)).collect();
        let today = When::now().day();
        let tomorrow = days_after(today, 1);
        self.calendar.update(cx, |calendar, cx| {
            calendar.allow(today, taken);
            calendar.toggle(Some(tomorrow), click, window, cx);
        });
    }
}

impl Of {
    fn part(&self) -> Part {
        match self {
            Of::Week(_) => Part::Hours,
            Of::Special(_) => Part::SpecialDays,
        }
    }
}
