//! Dates and times as a sentence says them, such as `January 1, 2027 at 11:30 am`.

use jiff::{
    Timestamp,
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};

/// The clock that dates are written and read by: the one of the workspace or of a number.
#[derive(Clone, Debug)]
pub struct Clock(TimeZone);

impl Clock {
    /// The clock of a zone like `Asia/Kolkata`, or this computer's own when there is none with
    /// that name.
    pub fn of(zone: Option<&str>) -> Clock {
        let zone = zone.and_then(|name| TimeZone::get(name).ok());
        Clock(zone.unwrap_or_else(TimeZone::system))
    }

    /// `January 1, 2027`. Times are in seconds since 1970 (UTC).
    pub fn date(&self, at: i64) -> String {
        self.write(at, "%B %-d, %Y")
    }

    /// `January 1, 2027 at 11:30 am`.
    pub fn date_and_time(&self, at: i64) -> String {
        self.write(at, "%B %-d, %Y at %-I:%M %P")
    }

    /// `December 2026`.
    pub fn month(&self, at: i64) -> String {
        self.write(at, "%B %Y")
    }

    /// `2027-01-01T11:30:00+05:30`, for a computer.
    pub fn stamp(&self, at: i64) -> String {
        self.write(at, "%Y-%m-%dT%H:%M:%S%:z")
    }

    /// Reads a moment that a computer wrote like that, by the clock that stands in it.
    pub fn stamped(written: &str) -> Option<i64> {
        let at = written.parse::<Timestamp>().ok()?;
        Some(at.as_second())
    }

    /// The day, like `2027-01-31`.
    pub fn day(&self, at: i64) -> String {
        self.write(at, "%Y-%m-%d")
    }

    /// Which day of the week it is, from 0 for Monday, and the minutes since its midnight.
    pub fn in_week(&self, at: i64) -> (usize, u32) {
        let at = Timestamp::from_second(at).unwrap_or_default();
        let at = at.to_zoned(self.0.clone());
        let day = at.weekday().to_monday_zero_offset();
        let minutes = i32::from(at.hour()) * 60 + i32::from(at.minute());
        (day.unsigned_abs().into(), minutes.unsigned_abs())
    }

    /// Reads a moment written like `2027-01-31 20:00`, a day like `2027-01-31`, or either of
    /// them as a sentence says it.
    pub fn read(&self, written: &str) -> Option<i64> {
        let written = written.trim();
        let day = |day: Date| day.to_datetime(Time::midnight());
        let moment: DateTime = written
            .parse()
            .or_else(|_| DateTime::strptime("%B %d, %Y at %I:%M %p", written))
            .or_else(|_| Date::strptime("%B %d, %Y", written).map(day))
            .ok()?;
        Some(
            moment
                .to_zoned(self.0.clone())
                .ok()?
                .timestamp()
                .as_second(),
        )
    }

    fn write(&self, at: i64, form: &str) -> String {
        let at = Timestamp::from_second(at).unwrap_or_default();
        at.to_zoned(self.0.clone()).strftime(form).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_written_and_read() {
        let clock = Clock::of(Some("Asia/Kolkata"));
        let at = clock.read("2027-01-01 11:30").unwrap();
        assert_eq!(at, 1_798_783_200);
        assert_eq!(clock.date_and_time(at), "January 1, 2027 at 11:30 am");
        assert_eq!(clock.date(at), "January 1, 2027");
        assert_eq!(clock.stamp(at), "2027-01-01T11:30:00+05:30");
        assert_eq!(clock.read("2027-01-01"), Some(at - 11 * 3_600 - 1_800));
        for written in [clock.date_and_time(at), clock.stamp(at)[..16].to_string()] {
            assert_eq!(clock.read(&written), Some(at), "{written}");
        }
        assert_eq!(clock.read(&clock.date(at)), clock.read("2027-01-01"));
        assert_eq!(clock.read("next week"), None);
        assert_eq!(clock.day(at), "2027-01-01");
        assert_eq!(clock.in_week(at), (4, 11 * 60 + 30));
    }
}
