//! The settings for calls as Meta has them.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::{ButtonFor, CallSettings, Hours};
use blank_whatsapp::{Weekday, call_language};
use serde_json::{Map, Value, json};

use super::settings::{field, put};

/// Under these words the number keeps the hours that Meta has. They can be others than the
/// ones Blank goes by.
const HOURS_AT_META: &str = "hours_at_meta";

fn on_or_off(on: bool) -> &'static str {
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

/// Takes over what Meta has, and leaves what only Blank knows: what is recorded, the special
/// days, and hours that Meta doesn't keep.
pub(super) fn from_meta(number: &mut WhatsAppNumber, known: CallSettings, calling: &Value) {
    let week = read_week(&calling["call_hours"]);
    let had: Option<Vec<Hours>> = field(&number.calls, HOURS_AT_META);
    let settings = CallSettings {
        on: calling["status"] == "ENABLED",
        // Somebody changed them at Meta when they are others than before.
        hours: match week == had {
            true => known.hours,
            false => week.clone(),
        },
        button_for: button_for(calling),
        offer_call_back: calling["callback_permission_status"] == "ENABLED",
        ..known
    };
    number.calls.insert(HOURS_AT_META.to_string(), json!(week));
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

/// The hours of a week out of Meta's, and nothing when Meta keeps none.
fn read_week(hours: &Value) -> Option<Vec<Hours>> {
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
