//! One field for each variable of a template: the samples in its form, and what one person
//! gets when it is sent.

use std::collections::BTreeMap;

use blank_whatsapp::{Product, Refusal};
use gpui::{
    App, Context, EventEmitter, Render, SharedString, Subscription, Window, div, prelude::*, px,
};

use super::{
    form_cell::FormCell,
    form_frame::FormFieldEvent,
    moment_fields::moment_read,
    value_input::{ValueInput, ValueKind},
};

/// A place that takes a value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueSlot {
    /// What the value is kept under, such as `1` or `header.1`.
    pub key: String,
    /// The words over its field, such as `Body {{1}}`.
    pub label: SharedString,
    /// What stands in the field at first.
    pub sample: String,
    /// What stands there in grey while the field is empty.
    pub hint: String,
    /// It may stay empty.
    pub optional: bool,
    /// The most characters it takes.
    pub max: Option<usize>,
    pub kind: ValueKind,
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
    input: ValueInput,
    _heard: Option<Subscription>,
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
        let (input, heard) = ValueInput::new(&slot, &value, window, cx);
        ValueField {
            slot,
            input,
            _heard: heard,
        }
    }

    /// Something was chosen in the field of `key`.
    pub(super) fn choose(
        &mut self,
        key: &str,
        take: impl FnOnce(&mut ValueInput),
        cx: &mut Context<Self>,
    ) {
        let mut fields = self.fields.iter_mut();
        if let Some(field) = fields.find(|field| field.slot.key == key) {
            take(&mut field.input);
            // A day without a time is no value yet, so nothing can be wrong with it.
            if !field.input.is_half() {
                cx.emit(ValueEvent {
                    key: key.to_string(),
                    what: FormFieldEvent::Changed,
                });
            }
            cx.notify();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    /// What stands in the fields, by the key of each slot.
    pub fn values(&self, cx: &App) -> BTreeMap<String, String> {
        self.read(|_| "", cx)
    }

    /// The same with the hints of the empty fields that have to be filled in, for a picture of
    /// the template.
    pub fn shown(&self, cx: &App) -> BTreeMap<String, String> {
        self.read(|slot| if slot.optional { "" } else { &slot.hint }, cx)
    }

    /// What stands in the fields, and what `or` says for what is missing in them.
    fn read(&self, or: impl Fn(&ValueSlot) -> &str, cx: &App) -> BTreeMap<String, String> {
        let mut day = None;
        let fields = self.fields.iter();
        let value = fields.map(|field| {
            let value = field.input.value(or(&field.slot), day, cx);
            if let ValueKind::Moment { .. } = field.slot.kind {
                day = moment_read(&value).map(|(day, _)| day);
            }
            (field.slot.key.clone(), value)
        });
        value.collect()
    }

    /// The products that stand in the fields, by their codes.
    pub fn products(&self, cx: &App) -> BTreeMap<String, Product> {
        let fields = self.fields.iter();
        let products = fields.flat_map(|field| field.input.products(cx));
        products
            .map(|product| (product.code.clone(), product.clone()))
            .collect()
    }

    /// Puts `value` into the field of `key`.
    pub fn set_value(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        self.kept.insert(key.to_string(), value.to_string());
        let mut fields = self.fields.iter_mut();
        if let Some(field) = fields.find(|field| field.slot.key == key) {
            field.input.set(value, cx);
        }
    }

    /// Shows mistakes under the fields whose keys they have in `at`.
    pub fn set_mistakes(&mut self, mistakes: Vec<Refusal>, cx: &mut Context<Self>) {
        self.mistakes = mistakes;
        for field in &self.fields {
            field.input.set_bad(self.is_bad(&field.slot.key), cx);
        }
        cx.notify();
    }

    /// Holds the field of `key`.
    pub fn hold(&self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut fields = self.fields.iter();
        if let Some(field) = fields.find(|field| field.slot.key == key) {
            field.input.hold(window, cx);
        }
    }

    fn is_bad(&self, key: &str) -> bool {
        self.at(key).any(|mistake| !mistake.warns)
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut cells = Vec::new();
        for field in &self.fields {
            let slot = &field.slot;
            let inputs = field.input.draw(slot, self.is_bad(&slot.key), cx);
            for (place, input) in inputs.into_iter().enumerate() {
                let cell = match (place, slot.kind) {
                    (1, ValueKind::Moment { at, .. }) => FormCell::new(at),
                    _ => FormCell::new(slot.label.clone()).mistakes(self.at(&slot.key)),
                };
                let cell = cell.columns(1).child(input);
                let cell = match self.one_column {
                    true => cell.quiet(),
                    false => cell.small(),
                };
                cells.push(if slot.optional { cell.optional() } else { cell });
            }
        }
        let line = div().w_full();
        let line = match self.one_column {
            true => line.flex().flex_col().gap(px(14.0)),
            false => line.grid().grid_cols(4).gap_x(px(16.0)).gap_y(px(12.0)),
        };
        line.children(cells)
    }
}
