//! What a list with a search field, filters and pages asks of the server.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::{
    Values,
    whatsapp::{ListName, ListOf, ValuesOf},
};
use gpui::{App, Entity, SharedString};

use super::{
    column::TableOrder,
    filter::{DaySpan, FilterValue, Picked},
    filter_row::FilterRow,
    find_field::FindField,
    pages::Pages,
};
use crate::cloud_time::LocalDay;

/// What the search field and the filters leave of a list. The key of each filter is the column
/// it is over. `beside` leaves one of them out, to read the values that one offers.
pub fn query_asked(
    find: &Entity<FindField>,
    filters: &Entity<FilterRow>,
    beside: Option<&str>,
    cx: &App,
) -> ListQuery {
    let words = find.read(cx).words(cx);
    let set = filters.read(cx).all_picked();
    let set = set.filter(|(key, _)| Some(key.as_ref()) != beside);
    ListQuery {
        sort: None,
        search: (!words.is_empty()).then(|| words.to_string()),
        filters: set.map(|(key, picked)| filter_asked(key, picked)).collect(),
    }
}

/// The rows of the page shown, in the order of the table.
pub fn list_asked(
    query: ListQuery,
    order: Option<&TableOrder>,
    pages: &Entity<Pages>,
    cx: &App,
) -> ListOf {
    let pages = pages.read(cx);
    ListOf {
        find: ListQuery {
            sort: order.map(|order| SortBy {
                column: order.key.to_string(),
                descending: order.falls,
            }),
            ..query
        },
        from: pages.offset(),
        count: pages.limit(),
    }
}

/// The values the filter over `column` offers, for the answer to an opened filter.
pub fn values_asked(list: ListName, column: &str, query: ListQuery) -> ValuesOf {
    ValuesOf {
        list,
        column: column.to_string(),
        find: query,
    }
}

/// The values that came, each with the words that `name` has for it.
pub fn values_offered(values: Values, name: impl Fn(&str) -> SharedString) -> Vec<FilterValue> {
    let values = values.values.into_iter();
    values
        .map(|value| FilterValue {
            words: name(&value.value),
            key: value.value.into(),
            count: value.count,
        })
        .collect()
}

/// What the filter over the column `key` leaves.
pub fn filter_asked(key: &SharedString, picked: &Picked) -> Filter {
    let column = key.to_string();
    match picked {
        Picked::Values(values) => Filter {
            column,
            keep: values.iter().map(|value| value.key.to_string()).collect(),
            from: None,
            to: None,
        },
        Picked::Days(span @ DaySpan { from, to, .. }) => Filter {
            column,
            keep: Vec::new(),
            from: (!span.is_ever()).then(|| day_written(*from)),
            to: Some(day_written(*to)),
        },
    }
}

/// A day as the database writes it, such as `2026-12-31`.
pub fn day_written(day: LocalDay) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}

/// The day that is [`day_written`] so.
pub fn day_read(written: &str) -> Option<LocalDay> {
    let mut parts = written.split('-');
    Some(LocalDay {
        year: parts.next()?.parse().ok()?,
        month: parts.next()?.parse().ok()?,
        day: parts.next()?.parse().ok()?,
    })
}
