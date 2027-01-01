//! What stands in the field of one value of a template: words, a moment, only a time,
//! products, or something about an order.

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize, icons};
use blank_whatsapp::Product;
use gpui::{
    AnyElement, App, Context, Entity, Focusable, SharedString, Subscription, Window, prelude::*,
};

use super::{
    form_frame::FormFieldEvent,
    form_text::FormText,
    moment_fields::{MomentFields, MomentPart, TIMES, in_words, moment_read, moment_written},
    value_fields::{ValueEvent, ValueFields, ValueSlot},
};
use crate::{
    cloud_time::{LocalDay, full_date_text},
    whatsapp::{
        catalog::value::{ProductsChanged, ProductsField, ProductsOf},
        payments::value::{OrderValue, OrderValueChanged, OrderValueField},
    },
};

/// How the value of a slot is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValueKind {
    /// It is typed.
    #[default]
    Typed,
    /// A day, and a time on it in a field of its own with the label `at`. `time` stands there
    /// until another is chosen.
    Moment {
        at: &'static str,
        time: Option<&'static str>,
    },
    /// A time on the day of the moment before it, or none.
    SameDay,
    /// Products of the catalog.
    Products(ProductsOf),
    /// An account for payments, or how far an order is.
    Order(OrderValue),
}

/// The field for one of them, with what stands in it.
pub(super) enum ValueInput {
    Typed(Entity<FormText>),
    Moment(MomentFields, Option<LocalDay>, Option<String>),
    SameDay(Entity<PickList>, Option<String>),
    Products(Entity<ProductsField>),
    Order(Entity<OrderValueField>),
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
            ValueKind::Moment { time, .. } => {
                let key = slot.key.clone();
                let then = move |this: &mut ValueFields, part, cx: &mut Context<ValueFields>| {
                    this.choose(&key, |input| input.take(part), cx);
                };
                let hint = moment_read(&slot.hint).map_or("", |(_, time)| time);
                let fields = MomentFields::new(&TIMES, hint, then, window, cx);
                let (day, time) = match moment_read(value) {
                    Some((day, time)) => (Some(day), Some(time)),
                    None => (None, time),
                };
                let time = time.map(str::to_string);
                (Self::Moment(fields, day, time), None)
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
            ValueKind::Products(of) => {
                let key = slot.key.clone();
                let field = cx.new(|cx| ProductsField::new(of, value, window, cx));
                let heard = cx.subscribe(&field, move |this, _, _: &ProductsChanged, cx| {
                    this.choose(&key, |_| {}, cx);
                });
                (Self::Products(field), Some(heard))
            }
            ValueKind::Order(of) => {
                let (key, hint) = (slot.key.clone(), &slot.hint);
                let field = cx.new(|cx| OrderValueField::new(of, value, hint, window, cx));
                let heard = cx.subscribe(&field, move |this, _, _: &OrderValueChanged, cx| {
                    this.choose(&key, |_| {}, cx);
                });
                (Self::Order(field), Some(heard))
            }
        }
    }

    /// The day or the time of a moment was chosen.
    fn take(&mut self, part: MomentPart) {
        if let Self::Moment(_, day, time) = self {
            match part {
                MomentPart::Day(chosen) => *day = Some(chosen),
                MomentPart::Time(chosen) => *time = Some(chosen),
            }
        }
    }

    fn take_time(&mut self, picked: Option<String>) {
        if let Self::SameDay(_, time) = self {
            *time = picked;
        }
    }

    /// What stands in it, with `or` for what is missing. `day` is the one of the moment before
    /// it.
    pub(super) fn value(&self, or: &str, day: Option<LocalDay>, cx: &App) -> String {
        let (day, time) = match self {
            Self::Typed(input) => {
                let text = input.read(cx).text(cx);
                return if text.is_empty() { or } else { text }.to_string();
            }
            Self::Moment(_, day, time) => {
                let or = moment_read(or);
                let time = time.as_deref().or(or.map(|(_, time)| time));
                (day.or(or.map(|(day, _)| day)), time)
            }
            Self::SameDay(_, time) => (day, time.as_deref()),
            Self::Products(field) => return field.read(cx).value(),
            Self::Order(field) => {
                let chosen = field.read(cx).value();
                return if chosen.is_empty() { or } else { chosen }.to_string();
            }
        };
        let moment = day.zip(time);
        moment.map_or_else(String::new, |(day, time)| moment_written(day, time))
    }

    /// Only the day or only the time of a moment is there.
    pub(super) fn is_half(&self) -> bool {
        matches!(self, Self::Moment(_, day, time) if day.is_some() != time.is_some())
    }

    pub(super) fn set(&mut self, value: &str, cx: &mut App) {
        match self {
            Self::Typed(input) => input.update(cx, |input, cx| input.set_text(value, cx)),
            Self::Moment(_, day, time) => {
                if let Some((known, at)) = moment_read(value) {
                    (*day, *time) = (Some(known), Some(at.to_string()));
                }
            }
            Self::SameDay(list, time) => {
                *time = moment_read(value).map(|(_, time)| time.to_string());
                let chosen = time.clone().map(SharedString::from);
                list.update(cx, |list, cx| list.set_chosen(chosen, cx));
            }
            Self::Products(field) => field.update(cx, |field, cx| field.set(value, cx)),
            Self::Order(field) => field.update(cx, |field, cx| field.set(value, cx)),
        }
    }

    pub(super) fn set_bad(&self, bad: bool, cx: &mut App) {
        match self {
            Self::Typed(input) => input.update(cx, |input, cx| input.set_bad(bad, cx)),
            Self::Products(field) => field.update(cx, |field, cx| field.set_bad(bad, cx)),
            Self::Order(field) => field.update(cx, |field, cx| field.set_bad(bad, cx)),
            _ => {}
        }
    }

    pub(super) fn hold(&self, window: &mut Window, cx: &mut App) {
        if let Self::Typed(input) = self {
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    /// The products that stand in it.
    pub(super) fn products<'a>(&self, cx: &'a App) -> Vec<&'a Product> {
        match self {
            Self::Products(field) => field.read(cx).products().collect(),
            _ => Vec::new(),
        }
    }

    /// What the cells of the field hold: one, or two for a moment.
    pub(super) fn draw(&self, slot: &ValueSlot, bad: bool, cx: &mut App) -> Vec<AnyElement> {
        match self {
            Self::Typed(input) => vec![input.clone().into_any_element()],
            Self::Moment(fields, day, time) => {
                let hint = moment_read(&slot.hint).map(|(day, _)| day);
                let words = day.or(hint).map_or_else(String::new, full_date_text);
                let id = SharedString::from(format!("day-{}", slot.key));
                let time = fields.time(time.as_deref(), cx);
                let day = fields.day(id, (words, icons::CALENDAR), bad, *day, cx);
                vec![day.into_any_element(), time.into_any_element()]
            }
            Self::SameDay(list, _) => vec![list.clone().into_any_element()],
            Self::Products(field) => vec![field.clone().into_any_element()],
            Self::Order(field) => vec![field.clone().into_any_element()],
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
    let (key, hint, max) = (slot.key.clone(), slot.hint.clone(), slot.max);
    let input = cx.new(|cx| {
        let mut input = FormText::with_input(window, cx, |input| {
            let input = input.with_placeholder(hint);
            match max {
                Some(max) => input.with_max_length(max),
                None => input,
            }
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
