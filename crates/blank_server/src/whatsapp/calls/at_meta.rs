//! The settings for calls as Meta has them.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::{ButtonFor, CallSettings, Greeting, Hours, Voicemail};
use blank_whatsapp::{
    CALL_LANGUAGES, Clock, FileRef, GREETINGS, Weekday, call_language, greeting,
    rules::numbers::{RINGS_FOR, minutes},
};
use serde_json::{Map, Value, json};

use super::settings::{field, put};

/// Under these words the number keeps Meta's id of its own greeting, and the hours that Meta
/// has. They can be others than the ones Blank goes by.
pub(super) const GREETING_ID: &str = "greeting_id";
pub(super) const HOURS_AT_META: &str = "hours_at_meta";

/// The settings as Meta takes them, each under Meta's name.
pub(super) fn for_meta(
    settings: &CallSettings,
    greeting_id: Option<&str>,
    clock: &Clock,
    zone: &str,
) -> Map<String, Value> {
    let (shown, countries) = match &settings.button_for {
        ButtonFor::Everyone => ("DEFAULT", &[][..]),
        ButtonFor::Nobody => ("DISABLE_ALL", &[][..]),
        ButtonFor::Countries(codes) => ("DEFAULT", &codes[..]),
    };
    let hours = match hours_for_meta(settings, clock) {
        Some(week) => json!({
            "status": "ENABLED",
            "timezone_id": zone,
            "weekly_operating_hours": written(week),
        }),
        None => json!({ "status": "DISABLED" }),
    };
    let voicemail = match &settings.voicemail {
        Some(voicemail) => json!({
            "status": "ENABLED",
            // It also starts when somebody declines, and when Blank does because it is closed.
            "triggers": ["REJECT", "TIMEOUT"],
            "audio": { "default": announcement(voicemail, greeting_id) },
        }),
        None => json!({ "status": "DISABLED" }),
    };
    let all = [
        ("status", json!(on_or_off(settings.on))),
        ("call_icon_visibility", json!(shown)),
        (
            "call_icons",
            json!({ "restrict_to_user_countries": countries }),
        ),
        ("call_hours", hours),
        (
            "callback_permission_status",
            json!(on_or_off(settings.offer_call_back)),
        ),
        ("voicemail", voicemail),
    ];
    all.map(|(name, value)| (name.to_string(), value))
        .into_iter()
        .collect()
}

pub(super) fn on_or_off(on: bool) -> &'static str {
    match on {
        true => "ENABLED",
        false => "DISABLED",
    }
}

/// What a call has to say so that Meta records it. Both people hear the reason first.
pub(super) fn recorded(settings: &CallSettings) -> Map<String, Value> {
    let Some(record) = &settings.record else {
        return Map::new();
    };
    let with = json!({
        "status": on_or_off(true),
        "purpose": record.reason,
        "announcement_language": call_language(&record.language).map_or("en", |known| known.1),
    });
    let kept = [("recording", record.sound), ("transcription", record.text)];
    let kept = kept.into_iter().filter(|(_, kept)| *kept);
    kept.map(|(name, _)| (name.to_string(), with.clone()))
        .collect()
}

/// The hours of the week that Meta can keep. Blank looks at every call itself, so Meta only
/// gets hours that never turn anybody away whom Blank would let through: none while a
/// voicemail has to work outside of them, or while a special day is open longer.
pub(super) fn hours_for_meta<'a>(settings: &'a CallSettings, clock: &Clock) -> Option<&'a [Hours]> {
    let week = settings.hours.as_deref()?;
    let inside = |(from, to): &(String, String), day: &Hours| {
        day.iter().any(|(opens, closes)| {
            minutes(opens) <= minutes(from) && minutes(to) <= minutes(closes)
        })
    };
    let fits = settings.special_days.iter().all(|special| {
        let day = clock.read(&special.day);
        let day = day.and_then(|at| week.get(clock.in_week(at).0));
        day.is_some_and(|day| special.hours.iter().all(|times| inside(times, day)))
    });
    let opens = week.iter().any(|day| !day.is_empty());
    (settings.voicemail.is_none() && opens && fits).then_some(week)
}

/// The hours of a week as Meta writes them. Its day ends a minute before midnight.
fn written(week: &[Hours]) -> Vec<Value> {
    let time = |time: &str| {
        let at = minutes(time).unwrap_or_default().min(24 * 60 - 1);
        format!("{:02}{:02}", at / 60, at % 60)
    };
    let days = Weekday::ALL.into_iter().zip(week);
    let times = days.flat_map(|(day, hours)| hours.iter().map(move |times| (day, times)));
    let times = times.map(|(day, (from, to))| {
        json!({
            "day_of_week": day.name().to_uppercase(),
            "open_time": time(from),
            "close_time": time(to),
        })
    });
    times.collect()
}

fn announcement(voicemail: &Voicemail, greeting_id: Option<&str>) -> Value {
    let after = voicemail.after_seconds;
    match &voicemail.greeting {
        Greeting::Meta { text, language } => json!({
            "announcement_source": "preset",
            "announcement_preset": greeting(text).unwrap_or(GREETINGS[0]).0,
            "announcement_language": call_language(language).map_or("en", |known| known.1),
            "timeout_seconds": after,
        }),
        // Meta's page shows the id as a number here.
        Greeting::Recording { .. } => json!({
            "announcement_source": "media",
            "announcement_media_id": greeting_id.and_then(|id| id.parse::<u64>().ok()),
            "timeout_seconds": after,
        }),
    }
}

/// Takes over what Meta has, and leaves what only Blank knows: what is recorded, the special
/// days, and hours that Meta doesn't keep.
pub(super) fn from_meta(number: &mut WhatsAppNumber, known: CallSettings, calling: &Value) {
    let week = read_week(&calling["call_hours"]);
    let had: Option<Vec<Hours>> = field(&number.calls, HOURS_AT_META);
    let media = &calling["voicemail"]["audio"]["default"]["announcement_media_id"];
    let media = media
        .as_u64()
        .map(|id| id.to_string())
        .or_else(|| media.as_str().map(str::to_string));
    let same_greeting = field(&number.calls, GREETING_ID) == media;
    let settings = CallSettings {
        on: calling["status"] == "ENABLED",
        // Somebody changed them at Meta when they are others than before.
        hours: match week == had {
            true => known.hours,
            false => week.clone(),
        },
        button_for: button_for(calling),
        voicemail: voicemail(&calling["voicemail"], known.voicemail, same_greeting),
        offer_call_back: calling["callback_permission_status"] == "ENABLED",
        ..known
    };
    number.calls.insert(HOURS_AT_META.to_string(), json!(week));
    number.calls.insert(GREETING_ID.to_string(), json!(media));
    if settings.voicemail.is_none() {
        number.voicemail_forced_at = None;
    }
    put(number, &settings);
}

fn button_for(calling: &Value) -> ButtonFor {
    if calling["call_icon_visibility"] == "DISABLE_ALL" {
        return ButtonFor::Nobody;
    }
    let codes = &calling["call_icons"]["restrict_to_user_countries"];
    let codes = codes.as_array().into_iter().flatten();
    let codes: Vec<String> = codes
        .filter_map(|code| code.as_str().map(str::to_string))
        .collect();
    match codes.is_empty() {
        true => ButtonFor::Everyone,
        false => ButtonFor::Countries(codes),
    }
}

fn voicemail(said: &Value, known: Option<Voicemail>, same_greeting: bool) -> Option<Voicemail> {
    if said["status"] != "ENABLED" {
        return None;
    }
    let audio = &said["audio"]["default"];
    let preset = audio["announcement_preset"].as_str().and_then(greeting);
    let after = audio["timeout_seconds"].as_u64().unwrap_or(20);
    let known = known.map(|known| known.greeting);
    Some(Voicemail {
        greeting: match (preset, known) {
            (Some((_, text)), _) => {
                let language = audio["announcement_language"].as_str();
                Greeting::Meta {
                    text: text.to_string(),
                    language: language
                        .and_then(call_language)
                        .unwrap_or(CALL_LANGUAGES[0])
                        .0
                        .to_string(),
                }
            }
            (None, Some(known @ Greeting::Recording { .. })) if same_greeting => known,
            // Somebody gave it to Meta in another way, so Blank doesn't have it.
            (None, _) => Greeting::Recording {
                file: FileRef::default(),
                seconds: 0,
            },
        },
        // Meta also has times in between when it turns the voicemail on by itself.
        after_seconds: RINGS_FOR
            .into_iter()
            .min_by_key(|seconds| after.abs_diff((*seconds).into()))
            .unwrap_or_default(),
    })
}

/// The hours of a week out of Meta's, and nothing when Meta keeps none.
pub(super) fn read_week(hours: &Value) -> Option<Vec<Hours>> {
    if hours["status"] != "ENABLED" {
        return None;
    }
    let all = hours["weekly_operating_hours"].as_array()?;
    let time = |time: &Value| {
        Some(match time.as_str()? {
            "2359" => "24:00".to_string(),
            time => format!("{}:{}", time.get(..2)?, time.get(2..)?),
        })
    };
    let week = Weekday::ALL.into_iter().map(|day| {
        let day = day.name().to_uppercase();
        let times = all.iter().filter(|times| times["day_of_week"] == day);
        let times =
            times.filter_map(|times| time(&times["open_time"]).zip(time(&times["close_time"])));
        let mut times: Hours = times.collect();
        times.sort();
        times
    });
    Some(week.collect())
}
