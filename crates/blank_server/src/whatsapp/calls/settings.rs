//! How a number takes calls as Blank keeps it, and when the business is open.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::{CallSettings, PhoneSystem};
use blank_whatsapp::{Clock, rules::numbers::minutes};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// How a number takes calls, without the special days that are over.
pub(super) fn known(number: &WhatsAppNumber, clock: &Clock, now: i64) -> CallSettings {
    let kept = Value::Object(number.calls.0.clone());
    let mut known: CallSettings = serde_json::from_value(kept).unwrap_or_default();
    let today = clock.day(now);
    known.special_days.retain(|special| special.day >= today);
    known.voicemail_forced_at = number.voicemail_forced_at;
    known.phone_system = phone_system(number);
    known
}

fn phone_system(number: &WhatsAppNumber) -> Option<PhoneSystem> {
    let system = number.phone_system.as_ref()?;
    Some(PhoneSystem {
        server: field(system, "server")?,
        port: field(system, "port")?,
    })
}

/// One field of what a number keeps, when it is there and can be read.
fn field<T: DeserializeOwned>(kept: &Map<String, Value>, name: &str) -> Option<T> {
    serde_json::from_value(kept.get(name)?.clone()).ok()
}

/// Whether the business takes calls at this moment.
pub(super) fn open_at(settings: &CallSettings, clock: &Clock, at: i64) -> bool {
    let (weekday, minute) = clock.in_week(at);
    let day = clock.day(at);
    let special = settings.special_days.iter().find(|other| other.day == day);
    let week = settings.hours.as_ref();
    let hours = special
        .map(|special| &special.hours)
        .or_else(|| week?.get(weekday));
    let is_in = |(from, to): &(String, String)| {
        let times = minutes(from).zip(minutes(to));
        times.is_some_and(|(from, to)| (from..to).contains(&minute))
    };
    hours.is_none_or(|hours| hours.iter().any(is_in))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_special_day_counts_before_the_week() {
        let times = |from: &str, to: &str| vec![(from.to_string(), to.to_string())];
        let clock = Clock::of(Some("Asia/Kolkata"));
        let mut week = vec![times("09:30", "19:00"); 6];
        week.push(Vec::new());
        let special = |day: &str, hours| blank_protocol::whatsapp::SpecialDay {
            day: day.to_string(),
            hours,
        };
        let settings = CallSettings {
            hours: Some(week),
            special_days: vec![
                special("2027-01-14", Vec::new()),
                special("2027-01-17", times("10:00", "24:00")),
            ],
            ..CallSettings::default()
        };
        let open = |moment: &str| open_at(&settings, &clock, clock.read(moment).unwrap());
        // A Wednesday, a Thursday and two Sundays.
        assert!(open("2027-01-13 09:30") && open("2027-01-13 18:59"));
        assert!(!open("2027-01-13 19:00") && !open("2027-01-14 12:00"));
        assert!(!open("2027-01-10 12:00") && open("2027-01-17 23:59"));
        assert!(open_at(&CallSettings::default(), &clock, 0));
    }
}
