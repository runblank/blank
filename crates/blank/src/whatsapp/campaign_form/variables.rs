//! The section with a field for each variable of the template.

use std::collections::BTreeMap;

use blank_whatsapp::{
    Refusal, ValueFrom,
    rules::values::{Slot, slots},
};
use gpui::{AnyElement, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px};

use super::{
    CampaignForm,
    value_field::{ValueChanged, ValueField},
};
use crate::whatsapp::parts::FormCell;

/// The fields of the variables, by their keys.
#[derive(Default)]
pub struct VariableFields {
    fields: BTreeMap<String, (Slot, Entity<ValueField>, Subscription)>,
}

impl VariableFields {
    /// Whether a menu of one of them is open. It is closed.
    pub fn dismiss(&self, cx: &mut Context<CampaignForm>) -> bool {
        for (_, field, _) in self.fields.values() {
            let menu = field.read(cx).menu().clone();
            if menu.read(cx).is_open() {
                menu.update(cx, |menu, cx| menu.close(cx));
                return true;
            }
        }
        false
    }
}

impl CampaignForm {
    /// The cells of the variables, when the template has some.
    pub(super) fn variables(
        &mut self,
        wrong: &[Refusal],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<FormCell> {
        let slots = slots(self.written.template.as_ref()?);
        let keys: Vec<&String> = slots.iter().map(|slot| &slot.key).collect();
        let fields = &mut self.variables.fields;
        fields.retain(|key, (known, _, _)| {
            keys.contains(&key) && slots.iter().any(|slot| slot == known)
        });
        if slots.is_empty() {
            return None;
        }
        let cells = slots.into_iter().filter_map(|slot| {
            let at = Some(slot.key.as_str());
            let wrong = wrong.iter().filter(|refusal| refusal.at.as_deref() == at);
            let wrong: Vec<Refusal> = wrong.cloned().collect();
            self.variable(slot, &wrong, window, cx)
        });
        let cells: Vec<AnyElement> = cells.collect();
        let grid = div().grid().grid_cols(4).gap_x(px(16.0)).gap_y(px(12.0));
        Some(
            FormCell::new("Variables")
                .columns(4)
                .child(grid.children(cells)),
        )
    }

    /// The cell of one variable.
    fn variable(
        &mut self,
        slot: Slot,
        wrong: &[Refusal],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (key, label) = (slot.key.clone(), SharedString::from(slot.label.clone()));
        let optional = slot.optional;
        let cell = |label: SharedString| {
            let cell = FormCell::new(label).columns(1).small();
            if optional { cell.optional() } else { cell }
        };
        let from = self.written.values.get(&key).cloned();
        let from = from.unwrap_or_else(|| ValueFrom::Text(String::new()));
        if !self.variables.fields.contains_key(&key) {
            let (field, heard) = make_field(&slot, window, cx);
            let known = (slot, field, heard);
            self.variables.fields.insert(key.clone(), known);
        }
        let (_, field, _) = self.variables.fields.get(&key)?;
        let columns = self.written.audience.iter();
        let columns = columns.flat_map(|chosen| chosen.columns.for_values());
        let columns = columns.map(|it| (it.name.clone().into(), it.title.clone()));
        let columns = columns.collect();
        field.update(cx, |field, cx| {
            field.show(&from, columns, !wrong.is_empty(), cx);
        });
        let cell = cell(label).mistakes(wrong).child(field.clone());
        Some(cell.into_any_element())
    }
}

fn make_field(
    slot: &Slot,
    window: &mut Window,
    cx: &mut Context<CampaignForm>,
) -> (Entity<ValueField>, Subscription) {
    let key = slot.key.clone();
    let (most, sample) = (slot.most, slot.sample.clone());
    let field = cx.new(|cx| ValueField::new(most, sample, window, cx));
    let heard = cx.subscribe(&field, move |this, _, ValueChanged(from), cx| {
        this.set_value(&key, from.clone(), cx);
    });
    (field, heard)
}
