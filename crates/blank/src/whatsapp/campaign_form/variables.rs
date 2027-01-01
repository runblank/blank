//! The section with a field for each variable of the template.

use std::collections::BTreeMap;

use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize, icons};
use blank_whatsapp::{
    Product, Refusal, ValueFrom,
    rules::values::{Slot, Takes, slots},
};
use gpui::{
    AnyElement, App, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px,
};

use super::{
    CampaignForm,
    value_field::{ValueChanged, ValueField},
    values::{day_and_time, moment},
};
use crate::{
    cloud_time::full_date_text,
    whatsapp::{
        catalog::value::{ProductsChanged, ProductsField, ProductsOf},
        parts::{
            FormCell, When,
            moment_fields::{MomentFields, MomentPart, TIMES, in_words},
        },
        payments::value::{OrderValue, OrderValueChanged, OrderValueField},
    },
};

/// The fields of one variable.
enum Fields {
    Value(Entity<ValueField>),
    Moment(MomentFields),
    /// A time on the day of another value.
    Time(Entity<PickList>),
    /// Products of the catalog, and the value that was put in last.
    Products(Entity<ProductsField>, String),
    /// The account that takes the payment.
    Account(Entity<OrderValueField>),
    /// Products that Meta picks for each person, and the parts of the catalog it can pick from.
    Picked(Entity<PickList>, Vec<String>),
}

/// The fields of the variables, by their keys.
#[derive(Default)]
pub struct VariableFields {
    fields: BTreeMap<String, (Slot, Fields, Option<Subscription>)>,
}

impl VariableFields {
    /// Whether a menu or a calendar of one of them is open. It is closed.
    pub fn dismiss(&self, cx: &mut Context<CampaignForm>) -> bool {
        for (_, fields, _) in self.fields.values() {
            match fields {
                Fields::Value(field) => {
                    let menu = field.read(cx).menu().clone();
                    if menu.read(cx).is_open() {
                        menu.update(cx, |menu, cx| menu.close(cx));
                        return true;
                    }
                }
                Fields::Moment(moment) => {
                    if moment.day.read(cx).is_open() {
                        moment.day.update(cx, |day, cx| day.close(cx));
                        return true;
                    }
                }
                Fields::Time(_)
                | Fields::Products(..)
                | Fields::Account(_)
                | Fields::Picked(..) => {}
            }
        }
        false
    }

    /// The products that are chosen, by their codes.
    pub fn products(&self, cx: &App) -> BTreeMap<String, Product> {
        let fields = self.fields.values();
        let fields = fields.filter_map(|(_, fields, _)| match fields {
            Fields::Products(field, _) => Some(field.read(cx)),
            _ => None,
        });
        let products = fields.flat_map(ProductsField::products);
        products
            .map(|product| (product.code.clone(), product.clone()))
            .collect()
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
        let picked = keys.iter().filter(|key| self.meta_picks(key));
        let picked: Vec<&String> = picked.copied().collect();
        let fields = &mut self.variables.fields;
        fields.retain(|key, (known, fields, _)| {
            let same = matches!(fields, Fields::Picked(..)) == picked.contains(&key);
            same && slots.iter().any(|slot| slot == known)
        });
        if slots.is_empty() {
            return None;
        }
        let cells = slots.into_iter().flat_map(|slot| {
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

    /// The cell of one variable, or both of a day with its time.
    fn variable(
        &mut self,
        slot: Slot,
        wrong: &[Refusal],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (key, label) = (slot.key.clone(), SharedString::from(slot.label.clone()));
        let (takes, optional) = (slot.takes, slot.optional);
        let cell = |label: SharedString| {
            let cell = FormCell::new(label).columns(1).small();
            if optional { cell.optional() } else { cell }
        };
        let from = self.written.values.get(&key).cloned();
        let from = from.unwrap_or_else(|| ValueFrom::Text(String::new()));
        if !self.variables.fields.contains_key(&key) {
            let (fields, heard) = match self.meta_picks(&key) {
                true => {
                    self.read_parts(cx);
                    picked_field(key.clone(), window, cx)
                }
                false => make_fields(&slot, window, cx),
            };
            let known = (slot, fields, heard);
            self.variables.fields.insert(key.clone(), known);
        }
        let text = match &from {
            ValueFrom::Text(text) => text.as_str(),
            ValueFrom::Column(_) => "",
        };
        let Some((_, fields, _)) = self.variables.fields.get_mut(&key) else {
            return Vec::new();
        };
        match fields {
            Fields::Value(field) => {
                let columns = self.written.audience.iter();
                let columns = columns.flat_map(|chosen| chosen.columns.for_values());
                let columns = columns.map(|it| (it.name.clone().into(), it.title.clone()));
                let columns = columns.collect();
                field.update(cx, |field, cx| {
                    field.show(&from, columns, !wrong.is_empty(), cx);
                });
                let cell = cell(label).mistakes(wrong).child(field.clone());
                vec![cell.into_any_element()]
            }
            Fields::Moment(moment) => {
                let known = day_and_time(text);
                let day = known.map(|(day, _)| day);
                let words = day.map_or_else(|| "Choose a date".to_string(), full_date_text);
                let id = SharedString::from(format!("day-{key}"));
                let bad = !wrong.is_empty();
                let day = moment.day(id, (words, icons::CHEVRON_DOWN), bad, day, cx);
                let time = known.map_or(LAST, |(_, time)| time);
                let time = moment.time(Some(time), cx);
                let name = match takes {
                    Takes::Moment(name) => name,
                    _ => "",
                };
                vec![
                    cell(label).mistakes(wrong).child(day).into_any_element(),
                    cell(name.into()).child(time).into_any_element(),
                ]
            }
            Fields::Time(list) => {
                let time = day_and_time(text).map(|(_, time)| SharedString::from(time.to_string()));
                list.update(cx, |list, cx| {
                    if list.chosen() != time.as_deref() {
                        list.set_chosen(time, cx);
                    }
                    list.set_bad(!wrong.is_empty(), cx);
                });
                let cell = cell(label).mistakes(wrong).child(list.clone());
                vec![cell.into_any_element()]
            }
            Fields::Products(field, last) => {
                let other = last != text;
                if other {
                    *last = text.to_string();
                }
                field.update(cx, |field, cx| {
                    // What was chosen in the field itself stands there already.
                    if other && field.value() != text {
                        field.set(text, cx);
                    }
                    field.set_bad(!wrong.is_empty(), cx);
                });
                let cell = cell(label).mistakes(wrong).child(field.clone());
                vec![cell.into_any_element()]
            }
            Fields::Account(field) => {
                field.update(cx, |field, cx| {
                    if field.value() != text {
                        field.set(text, cx);
                    }
                    field.set_bad(!wrong.is_empty(), cx);
                });
                let cell = cell(label).mistakes(wrong).child(field.clone());
                vec![cell.into_any_element()]
            }
            Fields::Picked(list, known) => {
                let mut parts = self.by_meta.parts.clone();
                // Also while Meta doesn't say, or when somebody removed it there.
                if !text.is_empty() && !parts.iter().any(|part| part == text) {
                    parts.push(text.to_string());
                }
                let chosen = if text.is_empty() { IN_STOCK } else { text };
                list.update(cx, |list, cx| {
                    if *known != parts {
                        list.set_choices(picks_from(&parts), cx);
                        *known = parts;
                    }
                    if list.chosen() != Some(chosen) {
                        list.set_chosen(Some(chosen.to_string().into()), cx);
                    }
                });
                let cell = cell("Products".into()).columns(2).child(list.clone());
                vec![cell.into_any_element()]
            }
        }
    }

    /// The day that the value `key` has, or today.
    fn day_of(&self, key: &str) -> crate::cloud_time::LocalDay {
        let day = match self.written.values.get(key) {
            Some(ValueFrom::Text(text)) => day_and_time(text).map(|(day, _)| day),
            _ => None,
        };
        day.unwrap_or_else(|| When::now().day())
    }

    /// Takes a day or a time for the value `key`.
    fn choose_moment(&mut self, key: &str, part: MomentPart, cx: &mut Context<Self>) {
        let time = match self.written.values.get(key) {
            Some(ValueFrom::Text(text)) => day_and_time(text).map(|(_, time)| time.to_string()),
            _ => None,
        };
        let time = time.unwrap_or_else(|| LAST.to_string());
        let (day, time) = match part {
            MomentPart::Day(day) => (day, time),
            MomentPart::Time(time) => (self.day_of(key), time),
        };
        self.set_value(key, ValueFrom::Text(moment(day, &time)), cx);
        // What ends on the same day goes along with it.
        let same_day = self.variables.fields.iter();
        let same_day = same_day.filter(|(_, (_, fields, _))| matches!(fields, Fields::Time(_)));
        let same_day: Vec<String> = same_day.map(|(key, _)| key.clone()).collect();
        for other in same_day {
            let text = match self.written.values.get(&other) {
                Some(ValueFrom::Text(text)) => text.clone(),
                _ => continue,
            };
            if let Some((_, time)) = day_and_time(&text) {
                self.set_value(&other, ValueFrom::Text(moment(day, time)), cx);
            }
        }
    }
}

/// The time that stands beside a day until somebody chooses another.
const LAST: &str = "23:59";
/// The value with the day that a [`Takes::SameDay`] goes along with.
const STARTS: &str = "starts";

/// What Meta picks from unless somebody names a part of the catalog. Its value stays empty.
const IN_STOCK: &str = "all in stock";

/// The choices for what Meta picks from: everything in stock, or one of `parts`.
fn picks_from(parts: &[String]) -> Vec<PickChoice> {
    let names = [IN_STOCK]
        .into_iter()
        .chain(parts.iter().map(String::as_str));
    let choice = |name: &str| {
        let words = format!("Meta picks for each person, from {name}");
        PickChoice::new(name.to_string(), words)
    };
    names.map(choice).collect()
}

/// The field for products that Meta picks for each person, in the value `key`.
fn picked_field(
    key: String,
    window: &mut Window,
    cx: &mut Context<CampaignForm>,
) -> (Fields, Option<Subscription>) {
    let list = cx.new(|cx| {
        PickList::new(window, cx)
            .with_choices(picks_from(&[]))
            .with_chosen(IN_STOCK)
            .with_no_none()
            .with_size(PickListSize::Tall)
    });
    let heard = cx.subscribe(&list, move |this, _, event, cx| {
        if let PickListEvent::Picked(part) = event {
            let part = part.as_ref().filter(|part| *part != IN_STOCK);
            let part = part.map(ToString::to_string).unwrap_or_default();
            this.set_value(&key, ValueFrom::Text(part), cx);
        }
    });
    (Fields::Picked(list, Vec::new()), Some(heard))
}

fn make_fields(
    slot: &Slot,
    window: &mut Window,
    cx: &mut Context<CampaignForm>,
) -> (Fields, Option<Subscription>) {
    let key = slot.key.clone();
    match slot.takes {
        Takes::Moment(_) => {
            let then = move |this: &mut CampaignForm, part, cx: &mut Context<CampaignForm>| {
                this.choose_moment(&key, part, cx);
            };
            (
                Fields::Moment(MomentFields::new(&TIMES, "", then, window, cx)),
                None,
            )
        }
        Takes::SameDay => {
            let choices = TIMES.map(|time| PickChoice::new(time, in_words(time)));
            let list = cx.new(|cx| {
                PickList::new(window, cx)
                    .with_choices(choices.to_vec())
                    .with_size(PickListSize::Tall)
            });
            let heard = cx.subscribe(&list, move |this, _, event, cx| {
                if let PickListEvent::Picked(time) = event {
                    let day = this.day_of(STARTS);
                    let time = time.as_ref().map(|time| moment(day, time));
                    this.set_value(&key, ValueFrom::Text(time.unwrap_or_default()), cx);
                }
            });
            (Fields::Time(list), Some(heard))
        }
        Takes::Product => products_field(key, ProductsOf::One, window, cx),
        Takes::Products => products_field(key, ProductsOf::Cards, window, cx),
        Takes::Sections => products_field(key, ProductsOf::Sections, window, cx),
        Takes::Account => {
            let account = OrderValue::Account;
            let field = cx.new(|cx| OrderValueField::new(account, "", "", window, cx));
            let heard = cx.subscribe(&field, move |this, field, _: &OrderValueChanged, cx| {
                let account = field.read(cx).value().to_string();
                this.set_value(&key, ValueFrom::Text(account), cx);
            });
            (Fields::Account(field), Some(heard))
        }
        _ => {
            let (most, sample) = (slot.most, slot.sample.clone());
            let field = cx.new(|cx| ValueField::new(most, sample, window, cx));
            let heard = cx.subscribe(&field, move |this, _, ValueChanged(from), cx| {
                this.set_value(&key, from.clone(), cx);
            });
            (Fields::Value(field), Some(heard))
        }
    }
}

/// The field for products of the catalog in the value `key`.
fn products_field(
    key: String,
    of: ProductsOf,
    window: &mut Window,
    cx: &mut Context<CampaignForm>,
) -> (Fields, Option<Subscription>) {
    let field = cx.new(|cx| ProductsField::new(of, "", window, cx));
    let heard = cx.subscribe(&field, move |this, field, _: &ProductsChanged, cx| {
        let codes = field.read(cx).value();
        this.set_value(&key, ValueFrom::Text(codes), cx);
        // The phone shows what they are called, which is read after the codes.
        cx.notify();
    });
    (Fields::Products(field, String::new()), Some(heard))
}
