//! The field for a day.

use blank_theme::ActiveTheme;
use gpui::{
    App, ClickEvent, Context, Div, ElementId, Entity, Subscription, div, prelude::*, px, svg,
};

use super::{DayChosen, DayMenu, FieldLook, day_read, day_written, form_frame};
use crate::cloud_time::LocalDay;

/// How high the field is.
const FIELD: f32 = 30.0;

/// The fields of one moment. The form holds the moment itself.
pub struct MomentFields {
    day: Entity<DayMenu>,
    _heard: Subscription,
}

impl MomentFields {
    /// `then` hears what was chosen.
    pub fn new<V: 'static>(
        then: impl Fn(&mut V, LocalDay, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) -> Self {
        let day = cx.new(|cx| DayMenu::new(FIELD, cx));
        let heard = cx.subscribe(&day, move |this, _, DayChosen(day), cx| {
            then(this, *day, cx)
        });
        Self { day, _heard: heard }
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
        let look = FieldLook {
            bad,
            disabled: false,
        };
        let field = form_frame(look, menu.read(cx).is_open(), cx)
            .id(id)
            .h(px(FIELD))
            .gap(px(5.0))
            .px(px(9.0))
            .cursor_pointer()
            .on_click({
                let menu = menu.clone();
                move |click: &ClickEvent, window, cx| {
                    menu.update(cx, |menu, cx| menu.toggle(chosen, click, window, cx));
                }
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

/// A day and a time as the functions take them, such as `2027-01-31 20:00`.
pub fn moment_written(day: LocalDay, time: &str) -> String {
    format!("{} {time}", day_written(day))
}

/// The day and the time in what is [`moment_written`].
pub fn moment_read(written: &str) -> Option<(LocalDay, &str)> {
    let (day, time) = written.trim().split_once(' ')?;
    Some((day_read(day)?, time))
}
