//! What stands in the field of one value of a template: words, a moment or only a time.

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize, icons};
use gpui::{
    AnyElement, App, Context, Entity, Focusable, SharedString, Subscription, Window, prelude::*,
};

use super::{
    form_frame::FormFieldEvent,
    form_text::FormText,
    moment_fields::{MomentFields, MomentPart, TIMES, in_words, moment_read, moment_written},
    value_fields::{ValueEvent, ValueFields, ValueSlot},
    when::When,
};
use crate::cloud_time::{LocalDay, full_date_text};

/// The time beside a day until somebody chooses another.
const LAST: &str = "23:59";

/// How the value of a slot is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValueKind {
    /// It is typed.
    #[default]
    Typed,
    /// A day, and a time on it in a field of its own with this label.
    Moment(&'static str),
    /// A time on the day of the moment before it, or none.
    SameDay,
}

/// The field for one of them, with what stands in it.
pub(super) enum ValueInput {
    Typed(Entity<FormText>),
    Moment(MomentFields, String),
    SameDay(Entity<PickList>, Option<String>),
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
            ValueKind::Moment(_) => {
                let key = slot.key.clone();
                let then = move |this: &mut ValueFields, part, cx: &mut Context<ValueFields>| {
                    this.choose(&key, |input| input.take(part), cx);
                };
                let fields = MomentFields::new(&TIMES, then, window, cx);
                (Self::Moment(fields, value.to_string()), None)
            }
            ValueKind::SameDay => {
                let key = slot.key.clone();
                let time = moment_read(value).map(|(_, time)| time.to_string());
                let choices = TIMES.map(|time| PickChoice::new(time, in_words(time)));
                let list = cx.new(|cx| {
                    let list = PickList::new(window, cx)
                        .with_choices(choices.to_vec())
                        .with_placeholder("None")
                        .with_size(PickListSize::Tall);
                    match &time {
                        Some(time) => list.with_chosen(time.clone()),
                        None => list,
                    }
                });
                let heard = cx.subscribe(&list, move |this, _, event, cx| {
                    if let PickListEvent::Picked(picked) = event {
                        let picked = picked.as_ref().map(SharedString::to_string);
                        this.choose(&key, |input| input.take_time(picked), cx);
                    }
                });
                (Self::SameDay(list, time), Some(heard))
            }
        }
    }

    /// The day or the time of a moment was chosen.
    fn take(&mut self, part: MomentPart) {
        if let Self::Moment(_, value) = self {
            let (day, time) = moment_read(value).unwrap_or_else(|| (When::now().day(), LAST));
            *value = match part {
                MomentPart::Day(day) => moment_written(day, time),
                MomentPart::Time(time) => moment_written(day, &time),
            };
        }
    }

    fn take_time(&mut self, picked: Option<String>) {
        if let Self::SameDay(_, time) = self {
            *time = picked;
        }
    }

    /// What stands in it. `day` is the one of the moment before it.
    pub(super) fn value(&self, day: Option<LocalDay>, cx: &App) -> String {
        match self {
            Self::Typed(input) => input.read(cx).text(cx).to_string(),
            Self::Moment(_, value) => value.clone(),
            Self::SameDay(_, time) => {
                let moment = day.zip(time.as_ref());
                moment.map_or_else(String::new, |(day, time)| moment_written(day, time))
            }
        }
    }

    pub(super) fn day(&self) -> Option<LocalDay> {
        match self {
            Self::Moment(_, value) => moment_read(value).map(|(day, _)| day),
            _ => None,
        }
    }

    pub(super) fn set(&mut self, value: &str, cx: &mut App) {
        match self {
            Self::Typed(input) => input.update(cx, |input, cx| input.set_text(value, cx)),
            Self::Moment(_, moment) => *moment = value.to_string(),
            Self::SameDay(list, time) => {
                *time = moment_read(value).map(|(_, time)| time.to_string());
                let chosen = time.clone().map(SharedString::from);
                list.update(cx, |list, cx| list.set_chosen(chosen, cx));
            }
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

    /// What the cells of the field hold: one, or two for a moment.
    pub(super) fn draw(&self, key: &str, bad: bool, cx: &mut App) -> Vec<AnyElement> {
        match self {
            Self::Typed(input) => vec![input.clone().into_any_element()],
            Self::Moment(fields, value) => {
                let known = moment_read(value);
                let day = known.map(|(day, _)| day);
                let words = day.map_or_else(|| "None".to_string(), full_date_text);
                let id = SharedString::from(format!("day-{key}"));
                let time = fields.time(known.map_or(LAST, |(_, time)| time), cx);
                let day = fields.day(id, (words, icons::CALENDAR), bad, day, cx);
                vec![day.into_any_element(), time.into_any_element()]
            }
            Self::SameDay(list, _) => vec![list.clone().into_any_element()],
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
