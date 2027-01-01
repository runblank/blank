//! When people can call: the days of the week, and the days that differ.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::Weekday;
use gpui::{AnyElement, ClickEvent, Context, Div, Window, div, prelude::*, px};

use super::{
    CHOICE, CallSettings, FIELD,
    choices::Pick,
    draft::{Draft, Part},
    row,
};
use crate::whatsapp::parts::{moment_fields::in_words, tick_mark};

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

impl CallSettings {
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
            let room = 2.0 * TIME + TO + BUTTON + 3.0 * GAP;
            if !day.open {
                let soft = cx.theme().colors.soft;
                let closed = div().flex_none().w(px(room)).text_color(soft);
                week = week.child(line(name).child(closed.child("Closed")));
                continue;
            }
            let (from, to) = day.times.first().cloned().unwrap_or_default();
            let times = format!("{} to {}", in_words(&from), in_words(&to));
            week = week.child(line(name).child(div().flex_none().w(px(room)).child(times)));
        }
        rows.push(week.into_any_element());
        rows
    }
}
