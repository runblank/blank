//! The times of actions in words, and a time as a person types it.

use jiff::civil;

use crate::{
    cloud_time::{LocalDay, LocalTime, clock_text, day_number, full_date_text, local_time, zone},
    days::WEEKDAY_NAMES,
    whatsapp::parts::{short_date, when::unix_now},
};

/// A moment to tell times from, on the workspace's own clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionClock {
    now: i64,
    zone: Option<String>,
}

impl ActionClock {
    /// This moment in the zone named `zone`, or in this computer's own without one.
    pub fn now(zone: Option<&str>) -> Self {
        Self::at(unix_now(), zone)
    }

    /// The moment `now`, in seconds since 1970.
    pub fn at(now: i64, zone: Option<&str>) -> Self {
        let zone = zone.map(str::to_string);
        Self { now, zone }
    }

    fn local(&self, at: i64) -> LocalTime {
        local_time(at, self.zone.as_deref())
    }

    /// Whether the moment has passed.
    pub fn has_passed(&self, at: i64) -> bool {
        at <= self.now
    }

    /// The day `at` falls on.
    pub fn day(&self, at: i64) -> LocalDay {
        self.local(at).day
    }

    /// The day it is now.
    pub fn today(&self) -> LocalDay {
        self.day(self.now)
    }

    /// The time of day: `9:00 am`.
    pub fn time(&self, at: i64) -> String {
        let local = self.local(at);
        clock_text(local.hour, local.minute)
    }

    /// How many days after today `at` falls.
    fn days_ahead(&self, at: i64) -> i64 {
        day_number(self.day(at)) - day_number(self.today())
    }

    fn day_word(&self, at: i64) -> Option<&'static str> {
        match self.days_ahead(at) {
            0 => Some("Today"),
            1 => Some("Tomorrow"),
            -1 => Some("Yesterday"),
            _ => None,
        }
    }

    /// In a list: `Today at 11:45 am` or `Jan 4, 2027 at 8:00 am`.
    pub fn in_list(&self, at: i64) -> String {
        let day = match self.day_word(at) {
            Some(word) => word.to_string(),
            None => short_date(self.day(at)),
        };
        format!("{day} at {}", self.time(at))
    }

    /// After `for` or `to`: `today at 10:12 am` or `Dec 30, 2026 at 4:40 pm`.
    pub fn after_word(&self, at: i64) -> String {
        match self.day_word(at) {
            Some(word) => format!("{} at {}", word.to_lowercase(), self.time(at)),
            None => self.in_list(at),
        }
    }

    /// In a sentence: `today at 10:12 am` or `on Dec 30, 2026 at 4:40 pm`.
    pub fn in_sentence(&self, at: i64) -> String {
        let on = if self.day_word(at).is_none() {
            "on "
        } else {
            ""
        };
        format!("{on}{}", self.after_word(at))
    }

    /// `at 10:14 am`, or with its day when that isn't the day of `before`.
    pub fn in_sentence_after(&self, before: i64, at: i64) -> String {
        if self.day(before) == self.day(at) {
            format!("at {}", self.time(at))
        } else {
            self.in_sentence(at)
        }
    }

    /// Over an opened action: `Friday, January 15, 2027 at 9:00 am`.
    pub fn in_full(&self, at: i64) -> String {
        let day = self.day(at);
        let weekday = WEEKDAY_NAMES[(day_number(day) + 3).rem_euclid(7) as usize];
        format!("{weekday}, {} at {}", full_date_text(day), self.time(at))
    }

    /// How long it is until then: `In 5 minutes`, `In 2 hours`, `Tomorrow` or `In 13 days`.
    /// `None` once it has passed.
    pub fn until(&self, at: i64) -> Option<String> {
        if self.has_passed(at) {
            return None;
        }
        let minutes = minutes(at - self.now);
        Some(match self.days_ahead(at) {
            _ if minutes < 60 => format!("In {}", counted(minutes, "minute")),
            0 => format!("In {}", counted(hours(minutes), "hour")),
            1 => "Tomorrow".to_string(),
            days => format!("In {}", counted(days, "day")),
        })
    }

    /// How long ago it was: `30 minutes ago`, `2 hours ago` or `3 days ago`.
    pub fn ago(&self, at: i64) -> String {
        format!("{} ago", span(self.now - at))
    }

    /// The moment on `day` at `hour` and `minute`.
    pub fn moment(&self, day: LocalDay, (hour, minute): (u8, u8)) -> Option<i64> {
        let day = civil::Date::new(day.year as i16, day.month as i8, day.day as i8).ok()?;
        let time = civil::Time::new(hour as i8, minute as i8, 0, 0).ok()?;
        let moment = day.to_datetime(time).to_zoned(zone(self.zone.as_deref()));
        Some(moment.ok()?.timestamp().as_second())
    }
}

/// How late something began: `5 minutes late`, `2 hours late` or `3 days late`.
pub fn late(seconds: i64) -> String {
    format!("{} late", span(seconds))
}

/// So much time in the unit that suits it.
fn span(seconds: i64) -> String {
    let minutes = minutes(seconds);
    match hours(minutes) {
        _ if minutes < 60 => counted(minutes, "minute"),
        hours if hours < 24 => counted(hours, "hour"),
        hours => counted((hours + 12) / 24, "day"),
    }
}

/// At least one: what is less than a minute away is never `0 minutes`.
fn minutes(seconds: i64) -> i64 {
    ((seconds + 30) / 60).max(1)
}

fn hours(minutes: i64) -> i64 {
    (minutes + 30) / 60
}

fn counted(count: i64, what: &str) -> String {
    let more = if count == 1 { "" } else { "s" };
    format!("{count} {what}{more}")
}

/// The hour and the minute in a time as people write it: `9`, `9:30`, `9 am`, `21:00`.
pub fn typed_time(text: &str) -> Option<(u8, u8)> {
    let text = text.trim().to_lowercase().replace('.', "");
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let half = [("am", 0), ("pm", 12)];
    let half = half.into_iter().find_map(|(word, after)| {
        let clock = text.strip_suffix(word)?;
        Some((clock.trim_end(), after))
    });
    let clock = half.map_or(text.as_str(), |(clock, _)| clock);
    let (hour, minute) = clock.split_once(':').unwrap_or((clock, "00"));
    if !digits(hour) || !digits(minute) || minute.len() != 2 {
        return None;
    }
    let (hour, minute): (u8, u8) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match half {
        Some((_, after)) if (1..=12).contains(&hour) => hour % 12 + after,
        Some(_) => return None,
        None => hour,
    };
    (hour < 24 && minute < 60).then_some((hour, minute))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_time::parse_time;

    const ZONE: Option<&str> = Some("Asia/Kolkata");

    fn at(text: &str) -> i64 {
        parse_time(&format!("{text}:00+05:30")).unwrap_or_default()
    }

    #[test]
    fn times_read_as_on_the_screens() {
        let clock = ActionClock::at(at("2027-01-02T11:40"), ZONE);
        let listed = |text| clock.in_list(at(text));
        assert_eq!(listed("2027-01-02T11:45"), "Today at 11:45 am");
        assert_eq!(listed("2027-01-03T00:00"), "Tomorrow at 12:00 am");
        assert_eq!(listed("2027-01-01T21:00"), "Yesterday at 9:00 pm");
        assert_eq!(listed("2027-01-04T08:00"), "Jan 4, 2027 at 8:00 am");
        let asked = at("2026-12-30T16:40");
        assert_eq!(clock.in_sentence(asked), "on Dec 30, 2026 at 4:40 pm");
        assert_eq!(
            clock.in_sentence_after(asked, at("2026-12-30T16:52")),
            "at 4:52 pm"
        );
        assert_eq!(
            clock.in_sentence_after(asked, at("2027-01-02T10:14")),
            "today at 10:14 am"
        );
        assert_eq!(
            clock.in_full(at("2027-01-15T09:00")),
            "Friday, January 15, 2027 at 9:00 am"
        );
    }

    #[test]
    fn what_is_left_and_what_is_late_is_rounded() {
        let clock = ActionClock::at(at("2027-01-02T11:40"), ZONE);
        let until = |text| clock.until(at(text));
        let words = |text: &str| Some(text.to_string());
        assert_eq!(until("2027-01-02T11:40"), None);
        assert_eq!(until("2027-01-02T11:41"), words("In 1 minute"));
        assert_eq!(until("2027-01-02T11:45"), words("In 5 minutes"));
        assert_eq!(until("2027-01-02T12:40"), words("In 1 hour"));
        assert_eq!(until("2027-01-02T17:00"), words("In 5 hours"));
        assert_eq!(until("2027-01-03T17:00"), words("Tomorrow"));
        assert_eq!(until("2027-01-15T09:00"), words("In 13 days"));
        let night = ActionClock::at(at("2027-01-02T23:50"), ZONE);
        assert_eq!(night.until(at("2027-01-03T00:05")), words("In 15 minutes"));
        assert_eq!(clock.ago(at("2027-01-02T11:10")), "30 minutes ago");
        assert_eq!(clock.ago(at("2026-12-30T11:40")), "3 days ago");
        assert_eq!(late(121), "2 minutes late");
        assert_eq!(late(2 * 3600), "2 hours late");
        assert_eq!(late(23 * 3600 + 1800), "1 day late");
        assert_eq!(late(3 * 86_400), "3 days late");
    }

    #[test]
    fn a_time_is_read_as_people_write_it() {
        let read = [
            ("9", (9, 0)),
            ("9:30", (9, 30)),
            ("9 am", (9, 0)),
            ("9:05PM", (21, 5)),
            ("12 am", (0, 0)),
            ("12:15 p.m.", (12, 15)),
            (" 21:00 ", (21, 0)),
            ("0:10", (0, 10)),
        ];
        for (text, time) in read {
            assert_eq!(typed_time(text), Some(time), "{text}");
        }
        for text in [
            "", "am", "24:00", "9:3", "9:60", "13 pm", "0 am", "soon", "-1",
        ] {
            assert_eq!(typed_time(text), None, "{text}");
        }
    }

    #[test]
    fn a_day_and_a_time_are_a_moment_in_the_workspaces_zone() {
        let clock = ActionClock::at(at("2027-01-02T11:40"), ZONE);
        let moment = at("2027-01-15T09:00");
        assert_eq!(clock.moment(clock.day(moment), (9, 0)), Some(moment));
    }
}
