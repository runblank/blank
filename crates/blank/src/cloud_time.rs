//! Dates and clock times for what a person reads.

use jiff::{Timestamp, tz::TimeZone};

use crate::days::{Day, MONTH_NAMES, days_from_civil};

/// A day of the local calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalDay {
    /// The year.
    pub year: i32,
    /// The month, from 1 to 12.
    pub month: u8,
    /// The day of the month.
    pub day: u8,
}

/// A moment on the local clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    /// The local day.
    pub day: LocalDay,
    /// The hour, from 0 to 23.
    pub hour: u8,
    /// The minute, from 0 to 59.
    pub minute: u8,
    /// The second, from 0 to 59.
    pub second: u8,
}

/// Reads a time written in the usual timestamp form, as seconds since 1970.
pub fn parse_time(text: &str) -> Option<i64> {
    text.parse::<Timestamp>().ok().map(Timestamp::as_second)
}

/// The zone named `name`, or this computer's own zone when it is not a known name.
pub(crate) fn zone(name: Option<&str>) -> TimeZone {
    name.and_then(|name| TimeZone::get(name).ok())
        .unwrap_or_else(TimeZone::system)
}

/// The local time at `unix` in the zone named `time_zone`, or this computer's own zone
/// when that name is not known.
pub fn local_time(unix: i64, time_zone: Option<&str>) -> LocalTime {
    let stamp = Timestamp::from_second(unix).unwrap_or(Timestamp::UNIX_EPOCH);
    let local = stamp.to_zoned(zone(time_zone));
    LocalTime {
        day: LocalDay {
            year: i32::from(local.year()),
            month: local.month() as u8,
            day: local.day() as u8,
        },
        hour: local.hour() as u8,
        minute: local.minute() as u8,
        second: local.second() as u8,
    }
}

/// The number of days from 1970 to `day`.
pub fn day_number(day: LocalDay) -> i64 {
    days_from_civil(Day {
        year: day.year,
        month: day.month,
        day: day.day,
    })
}

/// The month's name in words, such as `January`.
pub fn month_name(month: u8) -> &'static str {
    MONTH_NAMES
        .get(usize::from(month.saturating_sub(1)))
        .copied()
        .unwrap_or("")
}

/// A clock time in words: `2:00 am`, `12:05 pm`.
pub fn clock_text(hour: u8, minute: u8) -> String {
    let suffix = if hour < 12 { "am" } else { "pm" };
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{shown}:{minute:02} {suffix}")
}

/// A whole hour in words: `2:00 am`.
pub fn hour_text(hour: u8) -> String {
    clock_text(hour, 0)
}

/// A date in words, with its year only when it is not `this_year`: `January 26`.
pub fn date_text(day: LocalDay, this_year: i32) -> String {
    let month = month_name(day.month);
    if day.year == this_year {
        format!("{month} {}", day.day)
    } else {
        format!("{month} {}, {}", day.day, day.year)
    }
}

/// A day in words with its year always: `December 26, 2026`.
pub fn full_date_text(day: LocalDay) -> String {
    format!("{} {}, {}", month_name(day.month), day.day, day.year)
}
