//! The settings for calls as Meta has them.

use blank_protocol::whatsapp::CallSettings;
use blank_whatsapp::call_language;
use serde_json::{Map, Value, json};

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
