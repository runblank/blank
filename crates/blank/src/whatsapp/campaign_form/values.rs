//! The values of the variables: what they are at first, what one person gets, and what is
//! wrong with them.

use std::collections::BTreeMap;

use blank_protocol::whatsapp::AudiencePerson;
use blank_whatsapp::{
    Clock, Found, Product, Refusal, SentTemplate, Template, ValueFrom,
    rules::values::{Sending, Slot, Takes, check, slots},
};

use super::columns::Columns;
use crate::{
    cloud_time::LocalDay,
    whatsapp::{
        parts::{When, day_read, day_written, greeted_slots, month::days_after},
        payments::CURRENCY,
    },
};

/// So many days after today an offer ends until somebody chooses a day, at this time.
const OFFER_DAYS: i64 = 31;
const LAST_MINUTE: &str = "23:59";

/// What the rules put before the name of a value when they say what is wrong with it.
const IN_RULES: &str = "values.";

/// Where the value of each variable comes from until somebody says otherwise: the greeting
/// takes the first name, a variable that is called like a column takes that column, and the
/// others keep their samples.
pub fn first_values(template: &Template, columns: &Columns) -> BTreeMap<String, ValueFrom> {
    let greeted = greeted_slots(template);
    let value = |slot: &Slot| {
        let key = slot.key.as_str();
        if matches!(slot.takes, Takes::Moment(_)) {
            let day = days_after(When::now().day(), OFFER_DAYS);
            return ValueFrom::Text(moment(day, LAST_MINUTE));
        }
        let variable = plain(key.strip_prefix("header.").unwrap_or(key));
        let named = |title: &str| plain(title) == variable;
        let mut columns_of = columns.for_values();
        let same = columns_of.find(|column| named(&column.name) || named(&column.title));
        let greets = columns
            .greets()
            .filter(|_| greeted.iter().any(|at| at == key));
        match same.or(greets) {
            Some(column) => ValueFrom::Column(column.name.clone()),
            None => ValueFrom::Text(slot.sample.clone()),
        }
    };
    let slots = slots(template);
    let values = slots.iter().map(|slot| (slot.key.clone(), value(slot)));
    values.collect()
}

/// A name as it is compared: `First name` and `first_name` are the same.
fn plain(name: &str) -> String {
    name.trim().to_lowercase().replace([' ', '-'], "_")
}

/// A day and a time as the functions take them, such as `2027-01-31 20:00`.
pub fn moment(day: LocalDay, time: &str) -> String {
    format!("{} {time}", day_written(day))
}

/// The day and the time in a [`moment`].
pub fn day_and_time(moment: &str) -> Option<(LocalDay, &str)> {
    let (day, time) = moment.trim().split_once(' ')?;
    Some((day_read(day)?, time))
}

/// The values that are the same for everybody, and those of `person`.
pub fn values_of(
    values: &BTreeMap<String, ValueFrom>,
    person: Option<&AudiencePerson>,
) -> BTreeMap<String, String> {
    let value = |from: &ValueFrom| match from {
        ValueFrom::Text(text) => Some(text.clone()),
        ValueFrom::Column(column) => {
            let mut held = person?.values.iter();
            let held = held.find(|(name, _)| name == column);
            held.map(|(_, value)| value.clone())
        }
    };
    let values = values.iter();
    values
        .filter_map(|(key, from)| Some((key.clone(), value(from)?)))
        .collect()
}

/// What is wrong with the values that are the same for everybody, when the message goes out at
/// `at`, in seconds since 1970. Each has the key of its value in `at`.
pub fn wrong_values(
    template: &Template,
    values: &BTreeMap<String, ValueFrom>,
    at: i64,
) -> Vec<Refusal> {
    let clock = Clock::of(None);
    let wrong = check(template, &values_of(values, None), &sending(at, &clock));
    let wrong = wrong.into_iter().filter_map(|refusal| {
        let at = refusal.at.as_deref()?;
        let key = at.strip_prefix(IN_RULES).unwrap_or(at).to_string();
        let differs = matches!(values.get(&key), Some(ValueFrom::Column(_)));
        (!differs).then_some(Refusal {
            at: Some(key),
            ..refusal
        })
    });
    wrong.collect()
}

fn sending(at: i64, clock: &Clock) -> Sending<'_> {
    Sending {
        at,
        clock,
        currency: CURRENCY,
    }
}

/// The message as `person` gets it, with the chosen `products` by their codes.
pub fn message_for(
    template: &Template,
    values: &BTreeMap<String, ValueFrom>,
    products: &BTreeMap<String, Product>,
    person: Option<&AudiencePerson>,
    at: i64,
) -> SentTemplate {
    let clock = Clock::of(None);
    let found = Found {
        sending: sending(at, &clock),
        products,
    };
    template.filled(&values_of(values, person), &found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_is_read_as_it_was_written() {
        let day = LocalDay {
            year: 2027,
            month: 1,
            day: 31,
        };
        let written = moment(day, "20:00");
        assert_eq!(written, "2027-01-31 20:00");
        assert_eq!(day_and_time(&written), Some((day, "20:00")));
        assert_eq!(day_and_time("January 31"), None);
    }
}
