//! The fields for a day and for a time on it.

use blank_theme::ActiveTheme;
use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize};
use gpui::{
    App, ClickEvent, Context, Div, ElementId, Entity, Subscription, Window, div, prelude::*, px,
    svg,
};

use super::value_field::FIELD;
use crate::{
    cloud_time::{LocalDay, clock_text},
    whatsapp::parts::{DayChosen, DayMenu, FieldLook, form_frame},
};

/// What was chosen in [`MomentFields`].
pub enum MomentPart {
    Day(LocalDay),
    /// Written like `20:00`.
    Time(String),
}

/// The fields of one moment. The form holds the moment itself.
pub struct MomentFields {
    pub day: Entity<DayMenu>,
    time: Entity<PickList>,
    times: &'static [&'static str],
    disabled: bool,
    _heard: [Subscription; 2],
}

impl MomentFields {
    /// Offers `times`, each written like `20:00`. `then` hears what was chosen.
    pub fn new<V: 'static>(
        times: &'static [&'static str],
        then: impl Fn(&mut V, MomentPart, &mut Context<V>) + Clone + 'static,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let day = cx.new(|cx| DayMenu::new(FIELD, cx));
        let time = cx.new(|cx| {
            PickList::new(window, cx)
                .with_no_none()
                .with_size(PickListSize::Tall)
        });
        let by_day = then.clone();
        let heard = [
            cx.subscribe(&day, move |this, _, DayChosen(day), cx| {
                by_day(this, MomentPart::Day(*day), cx);
            }),
            cx.subscribe(&time, move |this, _, event, cx| {
                if let PickListEvent::Picked(Some(key)) = event {
                    then(this, MomentPart::Time(key.to_string()), cx);
                }
            }),
        ];
        Self {
            day,
            time,
            times,
            disabled: false,
            _heard: heard,
        }
    }

    /// Shows the moment without letting it be changed.
    pub fn set_disabled(&mut self, disabled: bool, cx: &mut App) {
        if self.disabled != disabled {
            self.disabled = disabled;
            self.time
                .update(cx, |list, cx| list.set_disabled(disabled, cx));
        }
    }

    /// The field for the time, with `chosen` in it, also when that isn't one of those offered.
    pub fn time(&self, chosen: &str, cx: &mut App) -> Entity<PickList> {
        let mut times = self.times.to_vec();
        if !times.contains(&chosen) {
            times.push(chosen);
            times.sort_unstable();
        }
        let choices = times.into_iter().map(|time| {
            let words = in_words(time);
            PickChoice::new(time.to_string(), words)
        });
        let choices = choices.collect();
        self.time.update(cx, |list, cx| {
            if list.chosen() != Some(chosen) {
                list.set_choices(choices, cx);
                list.set_chosen(Some(chosen.to_string().into()), cx);
            }
        });
        self.time.clone()
    }

    /// The field for the day, which says `words`, with an icon at its right.
    pub fn day(
        &self,
        id: impl Into<ElementId>,
        (words, icon): (String, &'static [u8]),
        bad: bool,
        chosen: Option<LocalDay>,
        cx: &App,
    ) -> Div {
        let menu = self.day.clone();
        let disabled = self.disabled;
        let look = FieldLook { bad, disabled };
        let field = form_frame(look, menu.read(cx).is_open(), cx)
            .id(id)
            .h(px(FIELD))
            .gap(px(5.0))
            .px(px(9.0))
            .when(!disabled, |field| {
                let menu = menu.clone();
                let open = move |click: &ClickEvent, window: &mut Window, cx: &mut App| {
                    menu.update(cx, |menu, cx| menu.toggle(chosen, click, window, cx));
                };
                field.cursor_pointer().on_click(open)
            })
            .child(div().flex_1().min_w_0().truncate().child(words))
            .child(
                svg()
                    .data(icon)
                    .flex_none()
                    .size(px(13.0))
                    .text_color(cx.theme().colors.soft),
            );
        div().relative().w_full().child(field).child(menu)
    }
}

/// `20:00` as `8:00 pm`.
pub fn in_words(time: &str) -> String {
    let parts = time.split_once(':');
    let parts = parts.and_then(|(hour, minute)| Some((hour.parse().ok()?, minute.parse().ok()?)));
    parts.map_or_else(
        || time.to_string(),
        |(hour, minute)| clock_text(hour, minute),
    )
}
