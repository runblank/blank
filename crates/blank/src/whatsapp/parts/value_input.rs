//! What stands in the field of one value of a template.

use gpui::{AnyElement, App, Context, Entity, Focusable, Subscription, Window, prelude::*};

use super::{
    form_frame::FormFieldEvent,
    form_text::FormText,
    value_fields::{ValueEvent, ValueFields, ValueSlot},
};

/// The field for a value, with what stands in it.
pub(super) enum ValueInput {
    Typed(Entity<FormText>),
}

impl ValueInput {
    /// The field of `slot` with `value` in it.
    pub(super) fn new(
        slot: &ValueSlot,
        value: &str,
        window: &mut Window,
        cx: &mut Context<ValueFields>,
    ) -> (Self, Option<Subscription>) {
        let (input, heard) = typed(slot, value, window, cx);
        (input, Some(heard))
    }

    /// What stands in it.
    pub(super) fn value(&self, cx: &App) -> String {
        let Self::Typed(input) = self;
        input.read(cx).text(cx).to_string()
    }

    pub(super) fn set(&mut self, value: &str, cx: &mut App) {
        let Self::Typed(input) = self;
        input.update(cx, |input, cx| input.set_text(value, cx));
    }

    pub(super) fn set_bad(&self, bad: bool, cx: &mut App) {
        let Self::Typed(input) = self;
        input.update(cx, |input, cx| input.set_bad(bad, cx));
    }

    pub(super) fn hold(&self, window: &mut Window, cx: &mut App) {
        let Self::Typed(input) = self;
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// What the cells of the field hold: one, or more.
    pub(super) fn draw(&self) -> Vec<AnyElement> {
        let Self::Typed(input) = self;
        vec![input.clone().into_any_element()]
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
