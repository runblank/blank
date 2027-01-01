//! One field for each variable of a template: the samples in its form, and what one person
//! gets when it is sent.

use std::collections::BTreeMap;

use blank_whatsapp::Refusal;
use gpui::{
    App, Context, Entity, EventEmitter, Focusable, Render, SharedString, Subscription, Window, div,
    prelude::*, px,
};

use super::{form_cell::FormCell, form_frame::FormFieldEvent, form_text::FormText};

/// A place that takes a value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueSlot {
    /// What the value is kept under, such as `1` or `header.1`.
    pub key: String,
    /// The words over its field, such as `Body {{1}}`.
    pub label: SharedString,
    /// What stands in the field at first.
    pub sample: String,
    /// It may stay empty.
    pub optional: bool,
    /// The most characters it takes.
    pub max: Option<usize>,
}

/// Something happened in the field of the value with this key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueEvent {
    pub key: String,
    pub what: FormFieldEvent,
}

/// The field of one slot.
struct ValueField {
    slot: ValueSlot,
    input: Entity<FormText>,
    _heard: Subscription,
}

/// The fields for the values of a template, four beside each other or one under the other.
pub struct ValueFields {
    fields: Vec<ValueField>,
    /// The values of variables that were taken out, in case they come back.
    kept: BTreeMap<String, String>,
    mistakes: Vec<Refusal>,
    one_column: bool,
}

impl ValueFields {
    /// Four beside each other, with small labels, for a form.
    pub fn new() -> Self {
        Self {
            fields: Vec::new(),
            kept: BTreeMap::new(),
            mistakes: Vec::new(),
            one_column: false,
        }
    }

    /// One under the other, for a dialog.
    pub fn one_column() -> Self {
        Self {
            one_column: true,
            ..Self::new()
        }
    }

    /// Shows a field for each of `slots`. Fields that were there before keep what is in them.
    pub fn set_slots(
        &mut self,
        slots: Vec<ValueSlot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = self.fields.iter().map(|field| &field.slot).eq(&slots);
        if same {
            return;
        }
        for (key, value) in self.values(cx) {
            self.kept.insert(key, value);
        }
        let mut before = std::mem::take(&mut self.fields);
        for slot in slots {
            let known = before
                .iter()
                .position(|field| field.slot.key == slot.key && field.slot.max == slot.max);
            let field = match known {
                Some(at) => ValueField {
                    slot,
                    ..before.swap_remove(at)
                },
                None => self.field(slot, window, cx),
            };
            self.fields.push(field);
        }
        cx.notify();
    }

    /// Starts again with these slots and their samples: for another template, and after the
    /// variables of this one got other names.
    pub fn start(&mut self, slots: Vec<ValueSlot>, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.clear();
        self.kept.clear();
        self.mistakes.clear();
        self.set_slots(slots, window, cx);
    }

    fn field(&self, slot: ValueSlot, window: &mut Window, cx: &mut Context<Self>) -> ValueField {
        let value = self.kept.get(&slot.key).unwrap_or(&slot.sample).clone();
        let max = slot.max;
        let input = cx.new(|cx| {
            let mut input = FormText::with_input(window, cx, |input| match max {
                Some(max) => input.with_max_length(max),
                None => input,
            });
            input.set_text(&value, cx);
            input
        });
        let key = slot.key.clone();
        let heard = cx.subscribe(&input, move |_, _, what: &FormFieldEvent, cx| {
            cx.emit(ValueEvent {
                key: key.clone(),
                what: *what,
            });
            cx.notify();
        });
        ValueField {
            slot,
            input,
            _heard: heard,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// What stands in the fields, by the key of each slot.
    pub fn values(&self, cx: &App) -> BTreeMap<String, String> {
        let fields = self.fields.iter();
        fields
            .map(|field| {
                let value = field.input.read(cx).text(cx).to_string();
                (field.slot.key.clone(), value)
            })
            .collect()
    }

    /// Puts `value` into the field of `key`.
    pub fn set_value(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        self.kept.insert(key.to_string(), value.to_string());
        if let Some(field) = self.fields.iter().find(|field| field.slot.key == key) {
            field
                .input
                .update(cx, |input, cx| input.set_text(value, cx));
        }
    }

    /// Shows mistakes under the fields whose keys they have in `at`.
    pub fn set_mistakes(&mut self, mistakes: Vec<Refusal>, cx: &mut Context<Self>) {
        self.mistakes = mistakes;
        for field in &self.fields {
            let bad = self.at(&field.slot.key).any(|mistake| !mistake.warns);
            field.input.update(cx, |input, cx| input.set_bad(bad, cx));
        }
        cx.notify();
    }

    /// Holds the field of `key`.
    pub fn hold(&self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.fields.iter().find(|field| field.slot.key == key) {
            let focus = field.input.focus_handle(cx);
            window.focus(&focus, cx);
        }
    }

    fn at<'a>(&'a self, key: &str) -> impl Iterator<Item = &'a Refusal> {
        let key = key.to_string();
        let mistakes = self.mistakes.iter();
        mistakes.filter(move |mistake| mistake.at.as_deref() == Some(key.as_str()))
    }
}

impl Default for ValueFields {
    fn default() -> Self {
        Self::new()
    }
}

impl EventEmitter<ValueEvent> for ValueFields {}

impl Render for ValueFields {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let cells = self.fields.iter().map(|field| {
            let cell = FormCell::new(field.slot.label.clone())
                .columns(1)
                .mistakes(self.at(&field.slot.key));
            let cell = match self.one_column {
                true => cell.quiet(),
                false => cell.small(),
            };
            let cell = if field.slot.optional {
                cell.optional()
            } else {
                cell
            };
            cell.child(field.input.clone())
        });
        let cells: Vec<FormCell> = cells.collect();
        let line = div().w_full();
        let line = match self.one_column {
            true => line.flex().flex_col().gap(px(14.0)),
            false => line.grid().grid_cols(4).gap_x(px(16.0)).gap_y(px(12.0)),
        };
        line.children(cells)
    }
}
