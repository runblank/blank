//! Dates and times in the words of the WhatsApp screens. Every date has its year. Only the
//! list of chats, the day line in a chat and the list of calls say "Today", "Yesterday" or a
//! time alone.

use std::time::{SystemTime, UNIX_EPOCH};

use jiff::{civil, tz::TimeZone};

use super::asked::day_read;
use crate::{
    cloud_time::{LocalDay, LocalTime, clock_text, day_number, full_date_text, local_time},
    days::{MONTH_NAMES, WEEKDAY_SHORT},
};

/// This moment, in seconds since 1970.
pub fn unix_now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

/// A moment as the screens write it, on this computer's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When(LocalTime);

impl When {
    /// The moment `unix`, in seconds since 1970.
    pub fn at(unix: i64) -> Self {
        Self::in_zone(unix, None)
    }

    /// This moment.
    pub fn now() -> Self {
        Self::at(unix_now())
    }

    /// The moment `unix` in the zone named `zone`, for a number that keeps another clock.
    pub fn in_zone(unix: i64, zone: Option<&str>) -> Self {
        Self(local_time(unix, zone))
    }

    /// The day it falls on.
    pub fn day(self) -> LocalDay {
        self.0.day
    }

    /// In a table: `Jan 2, 2027`.
    pub fn date(self) -> String {
        short_date(self.0.day)
    }

    /// In a table: `Dec 29, 2026 at 4:56 pm`.
    pub fn date_and_time(self) -> String {
        format!("{} at {}", self.date(), self.time())
    }

    /// In a sentence: `January 5, 2027`. The month and the day stay on one line.
    pub fn full_date(self) -> String {
        full_date_text(self.0.day).replacen(' ', "\u{a0}", 1)
    }

    /// In a sentence: `December 31, 2026 at 11:30 am`.
    pub fn full_date_and_time(self) -> String {
        format!("{} at {}", self.full_date(), self.time())
    }

    /// Under a message: `10:58 am`.
    pub fn time(self) -> String {
        clock_text(self.0.hour, self.0.minute)
    }

    /// At the right of a chat in the list: `10:58 am`, `Yesterday` or `Dec 29, 2026`.
    pub fn in_chats(self, now: When) -> String {
        match self.days_before(now) {
            0 => self.time(),
            1 => "Yesterday".to_string(),
            _ => self.date(),
        }
    }

    /// The day line in a chat: `Today`, `Yesterday` or `December 28, 2026`.
    pub fn day_line(self, now: When) -> String {
        match self.days_before(now) {
            0 => "Today".to_string(),
            1 => "Yesterday".to_string(),
            _ => self.full_date(),
        }
    }

    /// In the list of calls: `11:32 am`, `Yesterday at 11:16 am` or `Dec 29, 2026 at 4:56 pm`.
    pub fn in_calls(self, now: When) -> String {
        match self.days_before(now) {
            0 => self.time(),
            1 => format!("Yesterday at {}", self.time()),
            _ => self.date_and_time(),
        }
    }

    fn days_before(self, now: When) -> i64 {
        day_number(now.0.day) - day_number(self.0.day)
    }
}

/// When `day` begins on this computer's clock, in seconds since 1970.
pub fn day_begins(day: LocalDay) -> i64 {
    let date = civil::Date::new(day.year as i16, day.month as i8, day.day as i8);
    let begins = date.and_then(|date| date.to_zoned(TimeZone::system()));
    begins.map_or(0, |begins| begins.timestamp().as_second())
}

/// The day so many days after `day`, as a customer's phone shows it: `Tue, Jan 5, 2027`.
pub fn day_after(day: LocalDay, days: i64) -> String {
    let number = day_number(day) + days;
    let date = civil::Date::new(day.year as i16, day.month as i8, day.day as i8);
    let after = jiff::Span::new().try_days(days);
    let after = date.and_then(|date| date.checked_add(after?));
    let weekday = WEEKDAY_SHORT[(number + 3).rem_euclid(7) as usize];
    after.map_or(String::new(), |after| {
        let day = LocalDay {
            year: after.year().into(),
            month: after.month() as u8,
            day: after.day() as u8,
        };
        format!("{weekday}, {}", short_date(day))
    })
}

/// Two days and what lies between them: `Dec 1 to Dec 31, 2026`, with both years when they
/// differ, or one date when they are the same day.
pub fn date_span(from: LocalDay, to: LocalDay) -> String {
    if from == to {
        return short_date(from);
    }
    if from.year == to.year {
        return format!("{} {} to {}", month(from.month), from.day, short_date(to));
    }
    format!("{} to {}", short_date(from), short_date(to))
}

/// A day the database gives as `2027-01-05`, as a sentence has it: `January 5, 2027`.
pub fn written_day(day: &str) -> String {
    day_read(day).map_or(day.to_string(), full_date_text)
}

/// A day in a table: `Jan 2, 2027`.
pub fn short_date(day: LocalDay) -> String {
    format!("{} {}, {}", month(day.month), day.day, day.year)
}

fn month(number: u8) -> &'static str {
    MONTH_NAMES
        .get(usize::from(number.saturating_sub(1)))
        .map_or("", |name| &name[..3])
}

/// How long a call took: `20 sec`, `10 min`, `3 min 41 sec`.
pub fn length(seconds: u64) -> String {
    let (minutes, rest) = (seconds / 60, seconds % 60);
    match (minutes, rest) {
        (0, rest) => format!("{rest} sec"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, rest) => format!("{minutes} min {rest} sec"),
    }
}

/// The running time of a call or a recording: `3:41`.
pub fn running(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_time::parse_time;

    fn at(text: &str) -> When {
        When::in_zone(parse_time(text).unwrap_or_default(), Some("Asia/Kolkata"))
    }

    #[test]
    fn a_moment_reads_as_on_the_screens() {
        let call = at("2026-12-29T11:26:00Z");
        assert_eq!(call.date(), "Dec 29, 2026");
        assert_eq!(call.date_and_time(), "Dec 29, 2026 at 4:56 pm");
        assert_eq!(call.full_date(), "December\u{a0}29, 2026");
        assert_eq!(
            call.full_date_and_time(),
            "December\u{a0}29, 2026 at 4:56 pm"
        );
    }

    #[test]
    fn today_ends_at_midnight_on_the_persons_own_clock() {
        let now = at("2026-12-31T06:30:00Z");
        let early = at("2026-12-30T18:31:00Z");
        let late = at("2026-12-30T18:29:00Z");
        let before = at("2026-12-29T18:29:00Z");
        assert_eq!(early.in_chats(now), "12:01 am");
        assert_eq!(early.day_line(now), "Today");
        assert_eq!(late.in_chats(now), "Yesterday");
        assert_eq!(late.in_calls(now), "Yesterday at 11:59 pm");
        assert_eq!(before.in_chats(now), "Dec 29, 2026");
        assert_eq!(before.in_calls(now), "Dec 29, 2026 at 11:59 pm");
        assert_eq!(before.day_line(now), "December\u{a0}29, 2026");
    }

    #[test]
    fn a_span_says_the_year_once_when_it_can() {
        let day = |year, month, day| LocalDay { year, month, day };
        let end = day(2026, 12, 31);
        assert_eq!(date_span(day(2026, 12, 1), end), "Dec 1 to Dec 31, 2026");
        assert_eq!(
            date_span(day(2025, 12, 1), end),
            "Dec 1, 2025 to Dec 31, 2026"
        );
        assert_eq!(date_span(end, end), "Dec 31, 2026");
    }

    #[test]
    fn lengths_leave_out_what_is_nothing() {
        assert_eq!(length(20), "20 sec");
        assert_eq!(length(600), "10 min");
        assert_eq!(length(221), "3 min 41 sec");
        assert_eq!(running(221), "3:41");
        assert_eq!(running(5), "0:05");
    }

    #[test]
    fn a_day_after_another_keeps_its_weekday_and_year() {
        let day = |year, month, day| LocalDay { year, month, day };
        assert_eq!(day_after(day(2027, 1, 1), 4), "Tue, Jan 5, 2027");
        assert_eq!(day_after(day(2026, 12, 31), 1), "Fri, Jan 1, 2027");
    }
}
