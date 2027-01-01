//! What a long list can be narrowed by, and what is picked.

use std::ops::Range;

use gpui::SharedString;

use crate::cloud_time::LocalDay;

use super::{
    month::days_after,
    when::{date_span, day_begins},
};

/// One filter over a list, such as its status or the day it was edited.
#[derive(Clone, Debug)]
pub struct Filter {
    pub key: SharedString,
    pub title: SharedString,
    /// The spans offered beside the calendar. A filter without them is set to values.
    pub spans: Option<Vec<SpanChoice>>,
}

impl Filter {
    /// A filter that is set to some of the values found in the list.
    pub fn values(key: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            spans: None,
        }
    }

    /// A filter that is set to a span of days, with the usual ones offered.
    pub fn days(key: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        let spans = vec![
            SpanChoice::last("Today", 1),
            SpanChoice::last("Last 7 days", 7),
            SpanChoice::last("Last 30 days", 30),
            SpanChoice::last("Last 90 days", 90),
            SpanChoice::this_year("This year"),
        ];
        Self::values(key, title).spans(spans)
    }

    /// Offers these spans of days.
    pub fn spans(mut self, spans: Vec<SpanChoice>) -> Self {
        self.spans = Some(spans);
        self
    }
}

/// A span of days that has a name, such as "Last 7 days".
#[derive(Clone, Debug)]
pub struct SpanChoice {
    pub words: SharedString,
    begins: Begins,
    /// How many days after today it ends.
    to: i64,
}

/// When a span of days that has a name begins.
#[derive(Clone, Copy, Debug)]
enum Begins {
    /// So many days after today, or before it.
    Days(i64),
    /// On the first day of this year.
    ThisYear,
    /// With the first day there is.
    Ever,
}

impl SpanChoice {
    /// The `days` days that end today.
    pub fn last(words: impl Into<SharedString>, days: i64) -> Self {
        Self::between(words, 1 - days, 0)
    }

    /// From the first day of this year to today.
    pub fn this_year(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
            begins: Begins::ThisYear,
            to: 0,
        }
    }

    /// From `from` to `to` days after today, or before it.
    pub fn between(words: impl Into<SharedString>, from: i64, to: i64) -> Self {
        Self {
            words: words.into(),
            begins: Begins::Days(from),
            to,
        }
    }

    /// Every day up to `to` days after today, or before it.
    pub fn until(words: impl Into<SharedString>, to: i64) -> Self {
        Self {
            words: words.into(),
            begins: Begins::Ever,
            to,
        }
    }

    /// The days it means while it is `today`.
    pub fn on(&self, today: LocalDay) -> DaySpan {
        let new_year = LocalDay {
            month: 1,
            day: 1,
            ..today
        };
        DaySpan {
            from: match self.begins {
                Begins::Days(from) => days_after(today, from),
                Begins::ThisYear => new_year,
                Begins::Ever => DaySpan::EVER,
            },
            to: days_after(today, self.to),
            words: Some(self.words.clone()),
        }
    }
}

/// A span of days that is picked. Both ends belong to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaySpan {
    pub from: LocalDay,
    pub to: LocalDay,
    /// Its name, when it was picked by its name.
    pub words: Option<SharedString>,
}

impl DaySpan {
    /// Where a span begins that takes every day before its end.
    pub const EVER: LocalDay = LocalDay {
        year: 1,
        month: 1,
        day: 1,
    };

    /// Whether it takes every day before its end.
    pub fn is_ever(&self) -> bool {
        self.from == Self::EVER
    }

    /// From its first second to the first one after it, in seconds since 1970.
    pub fn seconds(&self) -> Range<i64> {
        day_begins(self.from)..day_begins(days_after(self.to, 1))
    }
}

/// A value that stands in the list, and how many rows have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterValue {
    pub key: SharedString,
    pub words: SharedString,
    pub count: u64,
}

/// What one filter is set to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    Values(Vec<FilterValue>),
    Days(DaySpan),
}

impl Picked {
    /// The words on the filter: two values, or the first one and how many more.
    pub fn words(&self) -> SharedString {
        match self {
            Self::Days(span) => match &span.words {
                Some(words) => words.clone(),
                None => date_span(span.from, span.to).into(),
            },
            Self::Values(values) => match values.as_slice() {
                [] => SharedString::default(),
                [only] => only.words.clone(),
                [first, second] => format!("{}, {}", first.words, second.words).into(),
                [first, more @ ..] => format!("{} and {} more", first.words, more.len()).into(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_count_today_as_their_last_day() {
        let day = |year, month, day| LocalDay { year, month, day };
        let today = day(2026, 12, 31);
        let week = SpanChoice::last("Last 7 days", 7).on(today);
        assert_eq!((week.from, week.to), (day(2026, 12, 25), today));
        let year = SpanChoice::this_year("This year").on(today);
        assert_eq!((year.from, year.to), (day(2026, 1, 1), today));
        let next = SpanChoice::between("Next 7 days", 0, 7).on(today);
        assert_eq!((next.from, next.to), (today, day(2027, 1, 7)));
        let old = SpanChoice::until("Overdue", -1).on(today);
        assert!(old.is_ever() && old.to == day(2026, 12, 30));
    }

    #[test]
    fn more_than_two_values_are_counted() {
        let value = |words: &'static str| FilterValue {
            key: words.into(),
            words: words.into(),
            count: 1,
        };
        let words = |values: &[&'static str]| {
            let values = values.iter().map(|words| value(words)).collect();
            Picked::Values(values).words().to_string()
        };
        assert_eq!(words(&["Active"]), "Active");
        assert_eq!(words(&["Active", "Paused"]), "Active, Paused");
        assert_eq!(
            words(&["Active", "Paused", "Archived"]),
            "Active and 2 more"
        );
    }
}
