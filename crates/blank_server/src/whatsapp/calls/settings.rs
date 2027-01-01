//! How a number takes calls: as Blank keeps it, as the function takes and gives it, and when
//! the business is open.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::{ButtonFor, CallSettings, Greeting, PhoneSystem};
use blank_whatsapp::{
    Clock, RecordedAs, SetCalls, SetRecording, SetVoicemail, SpecialDay, Weekday, country_name,
    rules::numbers::minutes,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// How many people a number can write to in a day before Meta turns on its calls.
pub(super) const TRUSTED_FROM: i32 = 2_000;

/// What the number keeps in a column of its own.
const APART: [&str; 2] = ["phone_system", "voicemail_forced_at"];

/// How a number takes calls, without the special days that are over.
pub(in crate::whatsapp) fn known(number: &WhatsAppNumber, clock: &Clock, now: i64) -> CallSettings {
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
pub(super) fn field<T: DeserializeOwned>(kept: &Map<String, Value>, name: &str) -> Option<T> {
    serde_json::from_value(kept.get(name)?.clone()).ok()
}

/// Puts the settings into what the number keeps, and leaves what else is there.
pub(super) fn put(number: &mut WhatsAppNumber, settings: &CallSettings) {
    if let Value::Object(mut new) = json!(settings) {
        new.retain(|name, _| !APART.contains(&name.as_str()));
        number.calls.extend(new);
    }
    number.can_call = can_call(number, settings);
}

/// Whether a call from Blank can go out.
pub(super) fn can_call(number: &WhatsAppNumber, settings: &CallSettings) -> bool {
    settings.on
        && !number.on_phone
        && number.phone_system.is_none()
        && number.people_a_day.is_none_or(|most| most >= TRUSTED_FROM)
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

/// The settings as the function takes and gives them.
pub(super) fn as_given(name: &str, settings: &CallSettings) -> SetCalls {
    let hours = settings.hours.iter().flatten().cloned();
    let special = settings.special_days.iter().map(|special| SpecialDay {
        day: special.day.clone(),
        hours: special.hours.clone(),
    });
    let voicemail = match &settings.voicemail {
        Some(voicemail) => {
            let (greeting, language) = match &voicemail.greeting {
                Greeting::Meta { text, language } => (Some(text.clone()), Some(language.clone())),
                Greeting::Recording { file, .. } => (file.path.clone(), None),
            };
            SetVoicemail {
                on: Some(true),
                greeting,
                language,
                after_seconds: Some(voicemail.after_seconds),
            }
        }
        None => SetVoicemail {
            on: Some(false),
            ..SetVoicemail::default()
        },
    };
    let record = match &settings.record {
        Some(record) => SetRecording {
            on: Some(true),
            reason: Some(record.reason.clone()),
            language: Some(record.language.clone()),
            keep: Some(match (record.sound, record.text) {
                (true, true) => RecordedAs::SoundAndText,
                (false, true) => RecordedAs::Text,
                _ => RecordedAs::Sound,
            }),
        },
        None => SetRecording {
            on: Some(false),
            ..SetRecording::default()
        },
    };
    SetCalls {
        number: name.to_string(),
        on: Some(settings.on),
        hours: Some(
            Weekday::ALL
                .map(Weekday::key)
                .into_iter()
                .zip(hours)
                .collect(),
        ),
        special_days: Some(special.collect()),
        button_for: Some(match &settings.button_for {
            ButtonFor::Everyone => "everyone".to_string(),
            ButtonFor::Nobody => "nobody".to_string(),
            ButtonFor::Countries(codes) => {
                let names = codes.iter().map(|code| country_name(code).unwrap_or(code));
                names.collect::<Vec<_>>().join(", ")
            }
        }),
        voicemail: Some(voicemail),
        offer_call_back: Some(settings.offer_call_back),
        record: Some(record),
        only_these_days: false,
    }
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
