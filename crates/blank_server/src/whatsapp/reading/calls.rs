//! Calls, in their list and in a chat.

use blank_db::{Database, WhatsAppCall, WhatsAppCalls, WhatsAppWith};
use blank_protocol::{
    Failure,
    whatsapp::{Call, CallKind, CallsOf, Listed, Said},
};
use blank_whatsapp::FileRef;

use super::{failed, file_at, find, listed};

/// A part of the list of calls.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: CallsOf,
) -> Result<Listed<Call>, Failure> {
    let of = match asked.missed {
        true => WhatsAppCalls::Missed,
        false => WhatsAppCalls::All,
    };
    let part = db.whatsapp_list::<WhatsAppWith<WhatsAppCall>>(of, find(asked.list));
    let part = part.await.map_err(failed)?;
    Ok(listed(part, |found| {
        call(found.row, found.person, found.phone)
    }))
}

/// One call with the name and the phone number of its chat.
pub(super) fn call(call: WhatsAppCall, person: String, phone: Option<String>) -> Call {
    let sound = call.recording.clone().or(call.voicemail_file.clone());
    let mut said: Vec<Said> = call.lines.iter().filter_map(line).collect();
    if said.is_empty() {
        let words = call.voicemail.clone().or(call.transcript.clone());
        said.extend(words.map(|text| Said {
            by: String::new(),
            text,
        }));
    }
    Call {
        kind: kind(&call),
        seconds: seconds(&call),
        sound: sound.map(sound_file),
        said,
        live: call.state != "ended",
        id: call.id,
        chat: call.chat,
        person,
        phone,
        number: call.number,
        taken_by: call.taken_by,
        at: call.started_at,
        call_back: call.missed,
    }
}

fn line(line: &serde_json::Value) -> Option<Said> {
    Some(Said {
        by: line["who"].as_str().unwrap_or_default().to_string(),
        text: line["text"].as_str()?.to_string(),
    })
}

/// A recording of a call or a voicemail, which Meta makes in this kind.
fn sound_file(path: String) -> FileRef {
    FileRef {
        mime: "audio/ogg".to_string(),
        ..file_at(&path)
    }
}

/// What a call was. One that still goes on is neither missed nor unanswered.
pub(super) fn kind(call: &WhatsAppCall) -> CallKind {
    let taken = call.answered || call.state != "ended";
    let voicemail = call.voicemail.is_some() || call.voicemail_file.is_some();
    match (call.from_customer, taken) {
        (true, true) => CallKind::Incoming,
        (true, false) if voicemail => CallKind::Voicemail,
        (true, false) => CallKind::Missed,
        (false, true) => CallKind::Outgoing,
        (false, false) => CallKind::NoAnswer,
    }
}

/// How long a call lasted, or how long its voicemail is.
pub(super) fn seconds(call: &WhatsAppCall) -> u32 {
    let seconds = match kind(call) {
        CallKind::Voicemail => call.voicemail_seconds.unwrap_or_default(),
        _ => call.seconds,
    };
    seconds.try_into().unwrap_or_default()
}
