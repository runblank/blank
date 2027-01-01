//! The values a template takes when it is sent: a field for each, and the template with them
//! in their places.

use std::collections::BTreeMap;

use blank_whatsapp::{
    ButtonKind, Clock, Found, Header, Location, Product, Refusal, SentSpecial, Template,
    TemplateKind,
    rules::{
        text::variables,
        values::{Sending, Slot, Takes, check, slots},
    },
};

use crate::{
    cloud_file::now_secs,
    whatsapp::{
        catalog::value::ProductsOf,
        parts::{
            ValueKind, ValueSlot, When, moment_written,
            month::days_after,
            sample_products::{AMOUNT, ORDER, STATE},
        },
        payments::{CURRENCY, value::OrderValue},
    },
};

/// What the rules put before the name of a value when they say what is wrong with it.
const IN_RULES: &str = "values.";

/// So many days after today a booking is, and an offer ends, as long as nobody has chosen a
/// day.
const BOOKING_DAYS: i64 = 7;
const OFFER_DAYS: i64 = 31;

/// An offer ends at the end of its last day until another time is chosen.
const LAST: &str = "23:59";

/// How the value is given.
fn kind_of(template: &Template, slot: &Slot) -> ValueKind {
    let is_booking = matches!(template.kind, TemplateKind::Booking(_));
    match slot.takes {
        Takes::Text
        | Takes::Phone
        | Takes::Email
        | Takes::Place
        | Takes::Quantity
        | Takes::Amount
        | Takes::OrderNumber => ValueKind::Typed,
        Takes::Moment(at) => {
            let time = (!is_booking).then_some(LAST);
            ValueKind::Moment { at, time }
        }
        Takes::SameDay => ValueKind::SameDay,
        Takes::Product => ValueKind::Products(ProductsOf::One),
        Takes::Products => ValueKind::Products(ProductsOf::Cards),
        Takes::Sections => ValueKind::Products(ProductsOf::Sections),
        Takes::Account => ValueKind::Order(OrderValue::Account),
        Takes::State => ValueKind::Order(OrderValue::State),
    }
}

/// What shows how the value of `slot` can look: its sample, or a moment that is still to come.
fn hint(template: &Template, slot: &Slot) -> String {
    let after = |days, time| moment_written(days_after(When::now().day(), days), time);
    match (&template.kind, slot.takes) {
        (TemplateKind::Booking(_), Takes::Moment(_)) => after(BOOKING_DAYS, "10:00"),
        (_, Takes::Moment(_)) => after(OFFER_DAYS, LAST),
        (_, Takes::OrderNumber) => ORDER.to_string(),
        (_, Takes::State) => STATE.name().to_string(),
        (_, Takes::Amount) if slot.sample.is_empty() => AMOUNT.to_string(),
        _ => slot.sample.clone(),
    }
}

/// What stands in the field at first: nothing, but for one thing and no costs on top of it.
fn starts_with(slot: &Slot) -> String {
    match slot.takes {
        Takes::Quantity | Takes::Amount => slot.sample.clone(),
        _ => String::new(),
    }
}

/// A field for each value of `template`, with its sample as a hint.
pub fn template_slots(template: &Template) -> Vec<ValueSlot> {
    let slots = slots(template).into_iter();
    let slots = slots.map(|slot| ValueSlot {
        kind: kind_of(template, &slot),
        sample: starts_with(&slot),
        hint: hint(template, &slot),
        key: slot.key,
        label: slot.label.into(),
        optional: slot.optional,
        max: slot.most,
    });
    slots.collect()
}

/// The same template with `values` in place of its samples.
pub fn template_with(template: &Template, values: &BTreeMap<String, String>) -> Template {
    let mut filled = template.clone();
    if let Header::Text { text } = &template.header {
        for variable in variables(text) {
            if let Some(value) = values.get(&format!("header.{variable}")) {
                filled.header_samples.insert(variable, value.clone());
            }
        }
    }
    if let Header::Location { place } = &mut filled.header {
        let value = |key: &str| values.get(key).cloned().unwrap_or_default();
        let (name, address) = (value("header.name"), value("header.address"));
        if !(name.is_empty() && address.is_empty()) {
            *place = Some(Location {
                name,
                address,
                ..Location::default()
            });
        }
    }
    for variable in variables(&template.body) {
        if let Some(value) = values.get(&variable) {
            filled.samples.insert(variable, value.clone());
        }
    }
    let code = values.get("code");
    for (place, button) in filled.buttons.iter_mut().enumerate() {
        if button.kind == ButtonKind::CopyCode {
            button.value = code.cloned().unwrap_or_default();
        } else if let Some(value) = values.get(&format!("button.{place}")) {
            button.sample = format!("{}{value}", button.value);
        }
    }
    if let TemplateKind::LimitedOffer(offer) = &mut filled.kind {
        offer.code = code.cloned().unwrap_or_default();
        if let Some(value) = values.get("button.0") {
            offer.sample = format!("{}{value}", offer.address);
        }
    }
    filled
}

/// The part of a template that only these `values` say, such as the day it is on, or the
/// products it shows. `products` are the chosen ones by their codes.
pub(super) fn special_with(
    template: &Template,
    values: &BTreeMap<String, String>,
    products: &BTreeMap<String, Product>,
) -> Option<SentSpecial> {
    let has_its_own = matches!(
        template.kind,
        TemplateKind::LimitedOffer(_)
            | TemplateKind::Booking(_)
            | TemplateKind::OrderDetails
            | TemplateKind::OrderStatus
    );
    let clock = Clock::of(None);
    let found = Found {
        sending: sending(&clock),
        products,
    };
    let says = has_its_own || !products.is_empty();
    let sent = says.then(|| template.filled(values, &found));
    sent.and_then(|sent| sent.special)
}

/// It goes out now.
fn sending(clock: &Clock) -> Sending<'_> {
    Sending {
        at: now_secs() as i64,
        clock,
        currency: CURRENCY,
    }
}

/// What is missing among `values`, and what Meta doesn't take. What has no field here is left
/// out.
pub fn wrong_values(template: &Template, values: &BTreeMap<String, String>) -> Vec<Refusal> {
    let clock = Clock::of(None);
    let sending = sending(&clock);
    let slots = template_slots(template);
    let wrong = check(template, values, &sending).into_iter();
    let wrong = wrong.map(|refusal| at_its_field(refusal, &slots));
    wrong.filter(|refusal| refusal.at.is_some()).collect()
}

/// The same no with the value named as its field is, or without one when it has no field.
pub(super) fn at_its_field(refusal: Refusal, slots: &[ValueSlot]) -> Refusal {
    let at = refusal.at.as_deref();
    let key = at.map(|at| at.strip_prefix(IN_RULES).unwrap_or(at));
    let slot = slots.iter().find(|slot| Some(slot.key.as_str()) == key);
    Refusal {
        at: slot.map(|slot| slot.key.clone()),
        ..refusal
    }
}

/// The keys of the variables that stand in a greeting, such as `Hi {{1}},`.
pub fn greeted_slots(template: &Template) -> Vec<String> {
    let header = match &template.header {
        Header::Text { text } => greeted(text).map(|name| format!("header.{name}")),
        _ => None,
    };
    let greeted = [header, greeted(&template.body).map(str::to_string)];
    // A number is never somebody's name.
    let slots = slots(template).into_iter();
    let named = slots.filter(|slot| !slot.sample.contains(char::is_numeric));
    let named = named.map(|slot| slot.key);
    named
        .filter(|key| greeted.iter().flatten().any(|greeted| greeted == key))
        .collect()
}

/// Puts the first name of the person who gets it into the greeting. What the other variables
/// stand for, nobody can tell, so their fields stay empty.
pub fn greet(slots: &mut [ValueSlot], template: &Template, name: &str) {
    for key in greeted_slots(template) {
        if let Some(slot) = slots.iter_mut().find(|slot| slot.key == key) {
            slot.sample = name.to_string();
        }
    }
}

/// The variable that follows one single word at the start of `text` and ends with a comma or
/// an exclamation mark.
fn greeted(text: &str) -> Option<&str> {
    let (greeting, rest) = text.trim_start().split_once("{{")?;
    let (variable, rest) = rest.split_once("}}")?;
    let word = greeting.trim_end();
    let one_word = !word.is_empty() && !word.contains(char::is_whitespace);
    let ends = rest.starts_with([',', '!', '\n']);
    (one_word && word.len() < greeting.len() && ends).then_some(variable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_greeting_gets_the_name() {
        assert_eq!(greeted("Hi {{1}}, your visit is on {{2}}."), Some("1"));
        assert_eq!(greeted("Hola {{first_name}}!"), Some("first_name"));
        assert_eq!(greeted("नमस्ते {{1}}, बिल {{2}}"), Some("1"));
        assert_eq!(greeted("Your code {{1}}, for today"), None);
        assert_eq!(greeted("Invoice {{1}} is due"), None);
        assert_eq!(greeted("{{1}}, hello"), None);
    }
}
