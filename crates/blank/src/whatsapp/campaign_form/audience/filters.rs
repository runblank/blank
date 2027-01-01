//! What the people of a list can be narrowed by: its days, and the columns in which the same
//! few values stand again and again.

use blank_core::{ColumnKind, Filter as Asked};
use gpui::SharedString;

use super::super::columns::{Column, Columns};
use crate::{
    cloud_time::{LocalDay, day_number},
    whatsapp::parts::{
        DaySpan, Filter, FilterValue, Picked, SpanChoice, When, day_read, month::days_after,
        short_date, values_offered,
    },
};

/// One filter for each column of `columns` that has a use as one, in their order.
pub fn filters_offered(columns: &Columns) -> Vec<Filter> {
    let today = When::now().day();
    let others = columns.others();
    let filters = others.filter_map(|column| {
        let filter = Filter::values(column.name.clone(), column.title.clone());
        match column.kind {
            ColumnKind::Date => Some(filter.spans(spans(column, today))),
            ColumnKind::Flag => Some(filter),
            ColumnKind::Text if column.repeats => Some(filter),
            _ => None,
        }
    });
    filters.collect()
}

/// The spans of days offered for a column: around today when some of its days are still to
/// come, such as for a payment that is due, or else before today.
fn spans(column: &Column, today: LocalDay) -> Vec<SpanChoice> {
    if column.ahead {
        return vec![
            SpanChoice::between("Next 7 days", 0, 7),
            SpanChoice::between("Next 30 days", 0, 30),
            SpanChoice::until("Overdue", -1),
        ];
    }
    let quarter = LocalDay {
        month: (today.month.saturating_sub(1)) / 3 * 3 + 1,
        day: 1,
        ..today
    };
    let before = day_number(quarter) - day_number(today) - 1;
    vec![
        SpanChoice::last("Last 30 days", 30),
        SpanChoice::last("Last 90 days", 90),
        SpanChoice::this_year("This year"),
        SpanChoice::until(format!("before {}", short_date(quarter)), before),
    ]
}

/// What a saved filter over `column` is set to.
pub fn picked(filter: &Asked, column: &Column) -> Picked {
    let values = filter.keep.iter().map(|value| FilterValue {
        key: value.clone().into(),
        words: value_words(value, column.kind),
        count: 0,
    });
    if !filter.keep.is_empty() || column.kind != ColumnKind::Date {
        return Picked::Values(values.collect());
    }
    let today = When::now().day();
    let day = |written: &Option<String>| day_read(written.as_deref()?);
    let from = day(&filter.from).unwrap_or(DaySpan::EVER);
    let to = day(&filter.to).unwrap_or(today);
    let offered = spans(column, today).into_iter();
    let mut offered = offered.map(|span| span.on(today));
    let named = offered.find(|span| (span.from, span.to) == (from, to));
    Picked::Days(named.unwrap_or_else(|| {
        DaySpan {
            from,
            to,
            words: (from == DaySpan::EVER)
                .then(|| format!("before {}", short_date(days_after(to, 1))).into()),
        }
    }))
}

/// The values that came for a filter, in words.
pub fn values_in_words(values: blank_protocol::Values, kind: ColumnKind) -> Vec<FilterValue> {
    values_offered(values, |value| value_words(value, kind))
}

/// What a value of a column is called.
pub fn value_words(value: &str, kind: ColumnKind) -> SharedString {
    match (kind, value) {
        (_, "") => "Empty".into(),
        (ColumnKind::Flag, "true") => "Yes".into(),
        (ColumnKind::Flag, "false") => "No".into(),
        _ => value.to_string().into(),
    }
}
