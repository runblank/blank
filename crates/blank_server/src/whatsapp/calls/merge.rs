//! What a change makes of the settings for calls.

use blank_protocol::whatsapp::{
    ButtonFor, CallSettings, Greeting, Recording, SpecialDay, Voicemail,
};
use blank_whatsapp::{
    CALL_LANGUAGES, Clock, FileRef, GREETINGS, RecordedAs, Refusal, SetCalls, SetRecording,
    SetVoicemail, Weekday, call_language, country_code, greeting, rules::numbers::RINGS_FOR,
};

use super::moment;
use crate::whatsapp::{
    files,
    functions::{By, Work},
};

/// The settings as they will be. What is missing in the change stays as it is.
pub(super) fn merged(
    work: &Work,
    known: &CallSettings,
    with: &SetCalls,
    clock: &Clock,
    wrong: &mut Vec<Refusal>,
) -> CallSettings {
    let mut now = known.clone();
    now.on = with.on.unwrap_or(known.on);
    now.offer_call_back = with.offer_call_back.unwrap_or(known.offer_call_back);
    if let Some(hours) = &with.hours {
        // A day that isn't named stays as it is, and is closed when there were no hours yet.
        let week = known.hours.clone().unwrap_or_default();
        let days = Weekday::ALL.into_iter().enumerate();
        let days = days.map(|(place, day)| hours.get(&day).or(week.get(place)).cloned());
        let days = days.map(Option::unwrap_or_default).collect();
        now.hours = (!hours.is_empty()).then_some(days);
    }
    if let Some(days) = &with.special_days {
        if with.only_these_days {
            now.special_days.clear();
        }
        let today = clock.day(moment());
        for (place, special) in days.iter().enumerate() {
            let at = format!("special_days.{place}.day");
            let day = clock.read(&special.day).map(|at| clock.day(at));
            let Some(day) = day.filter(|day| *day == special.day.trim()) else {
                let why = format!("There is no day {}.", special.day);
                wrong.push(Refusal::at(at, why).next("a day like 2027-01-14"));
                continue;
            };
            if day < today {
                // In a form it can have become yesterday meanwhile.
                if work.by != By::Hand {
                    wrong.push(Refusal::at(at, "Choose a time in the future."));
                }
                continue;
            }
            now.special_days.retain(|other| other.day != day);
            let hours = special.hours.clone();
            now.special_days.push(SpecialDay { day, hours });
        }
        now.special_days.sort_by(|a, b| a.day.cmp(&b.day));
    }
    if let Some(who) = &with.button_for {
        match button_for(who) {
            Ok(who) => now.button_for = who,
            Err(why) => wrong.push(why),
        }
    }
    if let Some(set) = &with.voicemail {
        now.voicemail = match set.on {
            Some(false) => None,
            _ => Some(voicemail(known.voicemail.clone(), set, wrong)),
        };
    }
    if let Some(set) = &with.record {
        now.record = match set.on {
            Some(false) => None,
            _ => Some(record(known.record.clone(), set, wrong)),
        };
    }
    now
}

fn button_for(who: &str) -> Result<ButtonFor, Refusal> {
    Ok(match who.trim().to_lowercase().as_str() {
        "everyone" => ButtonFor::Everyone,
        "nobody" => ButtonFor::Nobody,
        _ => {
            let code = |named: &str| {
                let why = format!("There is no country {}.", named.trim());
                let why = Refusal::at("button_for", why);
                let code = country_code(named).map(str::to_string);
                code.ok_or_else(|| why.next("everyone, nobody, or countries by name"))
            };
            let named = who.split(',').filter(|named| !named.trim().is_empty());
            let mut codes = named.map(code).collect::<Result<Vec<_>, _>>()?;
            codes.sort();
            codes.dedup();
            match codes.is_empty() {
                true => ButtonFor::Nobody,
                false => ButtonFor::Countries(codes),
            }
        }
    })
}

/// A recording stands in it by its path only, until it is read.
fn voicemail(known: Option<Voicemail>, set: &SetVoicemail, wrong: &mut Vec<Refusal>) -> Voicemail {
    let mut now = known.unwrap_or_else(|| Voicemail {
        greeting: Greeting::Meta {
            text: GREETINGS[1].1.to_string(),
            language: CALL_LANGUAGES[0].0.to_string(),
        },
        after_seconds: 20,
    });
    let spoken = match &now.greeting {
        Greeting::Meta { language, .. } => language.clone(),
        Greeting::Recording { .. } => CALL_LANGUAGES[0].0.to_string(),
    };
    let named = language(&set.language, "voicemail.language", wrong);
    if let Some(said) = &set.greeting {
        now.greeting = match (greeting(said), now.greeting) {
            (Some((_, text)), _) => Greeting::Meta {
                text: text.to_string(),
                language: spoken,
            },
            (None, Greeting::Recording { file, seconds }) if file.path.as_ref() == Some(said) => {
                Greeting::Recording { file, seconds }
            }
            (None, _) => Greeting::Recording {
                file: FileRef {
                    path: Some(said.clone()),
                    ..FileRef::default()
                },
                seconds: 0,
            },
        };
    }
    if let (Some(named), Greeting::Meta { language, .. }) = (named, &mut now.greeting) {
        *language = named;
    }
    if let Some(after) = set.after_seconds {
        if !RINGS_FOR.contains(&after) {
            let all = RINGS_FOR.map(|seconds| seconds.to_string()).join(", ");
            let why = files::wont_work("voicemail.after_seconds", &format!("{after} seconds"));
            wrong.push(why.next(format!("one of: {all}")));
        }
        now.after_seconds = after;
    }
    now
}

fn record(known: Option<Recording>, set: &SetRecording, wrong: &mut Vec<Refusal>) -> Recording {
    let mut now = known.unwrap_or_else(|| Recording {
        sound: true,
        text: false,
        reason: String::new(),
        language: CALL_LANGUAGES[0].0.to_string(),
    });
    if let Some(keep) = set.keep {
        now.sound = keep != RecordedAs::Text;
        now.text = keep != RecordedAs::Sound;
    }
    if let Some(reason) = &set.reason {
        now.reason = reason.trim().to_string();
    }
    if let Some(named) = language(&set.language, "record.language", wrong) {
        now.language = named;
    }
    now
}

fn language(named: &Option<String>, at: &str, wrong: &mut Vec<Refusal>) -> Option<String> {
    let named = named.as_deref()?;
    let known = call_language(named);
    if known.is_none() {
        let all = CALL_LANGUAGES.map(|(name, _)| name).join(", ");
        let why = format!("There is no language {named}.");
        wrong.push(Refusal::at(at, why).next(format!("one of: {all}")));
    }
    known.map(|(name, _)| name.to_string())
}
