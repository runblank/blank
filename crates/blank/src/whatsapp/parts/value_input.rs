//! What stands in the field of one value of a template: words or a moment.

use blank_ui::icons;
use gpui::{
    AnyElement, App, Context, Entity, Focusable, SharedString, Subscription, Window, prelude::*,
};

use super::{
    form_frame::FormFieldEvent,
    form_text::FormText,
    moment_fields::{MomentFields, moment_read, moment_written},
    value_fields::{ValueEvent, ValueFields, ValueSlot},
};
use crate::cloud_time::{LocalDay, full_date_text};

/// The time on a day.
const LAST: &str = "23:59";

/// How the value of a slot is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValueKind {
    /// It is typed.
    #[default]
    Typed,
    /// A day, until its last minute.
    Moment,
}

/// The field for one of them, with what stands in it.
pub(super) enum ValueInput {
    Typed(Entity<FormText>),
    Moment(MomentFields, String),
}

impl ValueInput {
    /// The field of `slot` with `value` in it.
    pub(super) fn new(
        slot: &ValueSlot,
        value: &str,
        window: &mut Window,
        cx: &mut Context<ValueFields>,
    ) -> (Self, Option<Subscription>) {
        match slot.kind {
            ValueKind::Typed => {
                let (input, heard) = typed(slot, value, window, cx);
                (input, Some(heard))
            }
            ValueKind::Moment => {
                let key = slot.key.clone();
                let then = move |this: &mut ValueFields, day, cx: &mut Context<ValueFields>| {
                    this.choose(&key, |input| input.take(day), cx);
                };
                let fields = MomentFields::new(then, cx);
                (Self::Moment(fields, value.to_string()), None)
            }
        }
    }

    /// The day of a moment was chosen.
    fn take(&mut self, day: LocalDay) {
        if let Self::Moment(_, value) = self {
            *value = moment_written(day, LAST);
        }
    }

    /// What stands in it.
    pub(super) fn value(&self, cx: &App) -> String {
        match self {
            Self::Typed(input) => input.read(cx).text(cx).to_string(),
            Self::Moment(_, value) => value.clone(),
        }
    }

    pub(super) fn set(&mut self, value: &str, cx: &mut App) {
        match self {
            Self::Typed(input) => input.update(cx, |input, cx| input.set_text(value, cx)),
            Self::Moment(_, moment) => *moment = value.to_string(),
        }
    }

    pub(super) fn set_bad(&self, bad: bool, cx: &mut App) {
        if let Self::Typed(input) = self {
            input.update(cx, |input, cx| input.set_bad(bad, cx));
        }
    }

    pub(super) fn hold(&self, window: &mut Window, cx: &mut App) {
        if let Self::Typed(input) = self {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    /// What the cells of the field hold: one, or more.
    pub(super) fn draw(&self, key: &str, bad: bool, cx: &mut App) -> Vec<AnyElement> {
        match self {
            Self::Typed(input) => vec![input.clone().into_any_element()],
            Self::Moment(fields, value) => {
                let day = moment_read(value).map(|(day, _)| day);
                let words = day.map_or_else(|| "None".to_string(), full_date_text);
                let id = SharedString::from(format!("day-{key}"));
                let day = fields.day(id, (words, icons::CALENDAR), bad, day, cx);
                vec![day.into_any_element()]
            }
        }
    }
}

/// A field to type in, with `value` in it.
fn typed(
    slot: &ValueSlot,
    value: &str,
    window: &mut Window,
    cx: &mut Context<ValueFields>,
) -> (ValueInput, Subscription) {
    let (key, max) = (slot.key.clone(), slot.max);
    let input = cx.new(|cx| {
        let mut input = FormText::with_input(window, cx, |input| match max {
            Some(max) => input.with_max_length(max),
            None => input,
        });
        input.set_text(value, cx);
        input
    });
    let heard = cx.subscribe(&input, move |_, _, what: &FormFieldEvent, cx| {
        let (key, what) = (key.clone(), *what);
        cx.emit(ValueEvent { key, what });
        cx.notify();
    });
    (ValueInput::Typed(input), heard)
}
