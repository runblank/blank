//! Setting how a number takes calls.

use std::path::PathBuf;

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{CallSettings, Greeting, Part};
use blank_whatsapp::{
    Clock, FileRef, Refusal, SetCalls,
    refusals::chats,
    rules::numbers::{check_calls, wrong_greeting},
};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    at_meta::{GREETING_ID, HOURS_AT_META, for_meta, read_week},
    merge::merged,
    moment,
    settings::{TRUSTED_FROM, as_given, field, known, put},
};
use crate::whatsapp::{
    account, files,
    functions::{Answer, Came, Step, Work, broke, nothing_stops},
    links, may, news,
    save_number::{at_meta, change},
    voice::{self, Voice},
};

/// What a greeting of the business is uploaded for. Meta keeps it as long as it is used.
const GREETING_USE: &str = "call_voicemail_announcement";

pub(in crate::whatsapp) async fn set_calls(
    work: &Work,
    with: SetCalls,
    step: Step,
) -> Answer<SetCalls> {
    let _alone = work.shared.whatsapp.calls.setting.lock().await;
    let number = links::number(work, &with.number).await?;
    let clock = Clock::of(Some(work.db.time_zone()));
    usable(&number, &clock)?;
    let before = known(&number, &clock, moment());
    let mut wrong = Vec::new();
    let few = number.people_a_day.filter(|most| *most < TRUSTED_FROM);
    if let (Some(true), false, Some(most)) = (with.on, before.on, few) {
        wrong.push(chats::no_calls_yet(most.try_into().unwrap_or_default()));
    }
    let mut after = merged(work, &before, &with, &clock, &mut wrong);
    let recording = match new_recording(&before, &after) {
        Some(path) => heard(work, path).await.map_err(|why| wrong.push(why)).ok(),
        None => None,
    };
    wrong.extend(check_calls(&as_given(&number.name, &after)));
    let warned = nothing_stops(wrong)?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    if recording.is_some() {
        let new = after.clone();
        let keep = move |row: &mut WhatsAppNumber| put(row, &new);
        may::change(&work.db, &[&number.name], keep).await?;
    }
    let mut greeting_id = field::<String>(&number.calls, GREETING_ID);
    if let (Some(recording), Some(voicemail)) = (recording, &mut after.voicemail) {
        let (file, id) = hand_over(work, &number, &recording).await?;
        greeting_id = Some(id);
        voicemail.greeting = Greeting::Recording {
            file,
            seconds: recording.1.seconds,
        };
    }
    let zone = work.db.time_zone();
    let told = for_meta(&after, greeting_id.as_deref(), &clock, zone);
    // A number that Meta wasn't asked about yet may have anything set there.
    let had = match number.calls.is_empty() {
        true => Map::new(),
        false => for_meta(
            &before,
            field::<String>(&number.calls, GREETING_ID).as_deref(),
            &clock,
            zone,
        ),
    };
    let hours = read_week(&told["call_hours"]);
    let chosen = with.voicemail.is_some();
    let new = after.clone();
    let keep = move |row: &mut WhatsAppNumber| {
        put(row, &new);
        row.calls
            .insert(GREETING_ID.to_string(), json!(greeting_id));
        row.calls.insert(HOURS_AT_META.to_string(), json!(hours));
        // Somebody has decided about the voicemail since.
        row.voicemail_forced_at = row.voicemail_forced_at.filter(|_| !chosen);
    };
    let row = change(work, &number.name, keep).await?;
    let mut changes = told;
    changes.retain(|name, value| had.get(name) != Some(value));
    if let Err(no) = tell(work, &number, changes).await {
        back(work, number).await?;
        return Err(no);
    }
    news::changed(&work.shared, &[Part::Standing, Part::Number], None);
    Ok((Came::Done(as_given(&row.name, &after)), warned))
}

/// Calls can only be set for a number that is used only in Blank, and that Meta still knows.
pub(super) fn usable(number: &WhatsAppNumber, clock: &Clock) -> Result<(), Vec<Refusal>> {
    if number.on_phone {
        let why = chats::calls_on_the_phone();
        return Err(vec![why.next("nothing in Blank: it is set on the phone")]);
    }
    if let Some(why) = account::disconnected(number, clock) {
        return Err(vec![why]);
    }
    Ok(())
}

/// Gives Meta what is new.
pub(super) async fn tell(
    work: &Work,
    number: &WhatsAppNumber,
    changes: Map<String, Value>,
) -> Result<(), Vec<Refusal>> {
    if changes.is_empty() {
        return Ok(());
    }
    let told = async {
        let (meta, id) = at_meta(work, number)?;
        let with = json!({ "calling": changes });
        meta.ask(Method::POST, &format!("{id}/settings"), &with)
            .await
    };
    told.await.map(drop).map_err(|no| vec![no.refusal()])
}

/// Puts back what a number kept about its calls before Meta said no.
pub(super) async fn back(work: &Work, before: WhatsAppNumber) -> Result<(), Vec<Refusal>> {
    let name = before.name.clone();
    let back =
        work.db
            .change_whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[&name], move |row| {
                row.calls = before.calls;
                row.phone_system = before.phone_system;
                row.can_call = before.can_call;
                row.voicemail_forced_at = before.voicemail_forced_at;
            });
    back.await.map(drop).map_err(broke)
}

/// The path of a greeting that isn't the one from before.
fn new_recording<'a>(before: &CallSettings, after: &'a CallSettings) -> Option<&'a str> {
    let after = &after.voicemail.as_ref()?.greeting;
    let before = before.voicemail.as_ref().map(|before| &before.greeting);
    match after {
        Greeting::Recording { file, .. } if before != Some(after) => file.path.as_deref(),
        _ => None,
    }
}

/// A greeting of the business: its name, and its sound as Meta takes it.
struct Heard(String, Voice);

/// Reads a recording that somebody chose, and listens how long it is.
async fn heard(work: &Work, path: &str) -> Result<Heard, Refusal> {
    let at = "voicemail.greeting";
    if path.trim().is_empty() {
        return Err(Refusal::empty(at, "No file yet"));
    }
    let file = FileRef {
        name: path.rsplit('/').next().unwrap_or(path).to_string(),
        path: Some(path.to_string()),
        ..FileRef::default()
    };
    let found = files::given(work, &file).await;
    let found = found.ok_or_else(|| files::not_there(work, at, &file))?;
    if found.file.size > files::MOST_READ {
        return Err(files::wont_work(at, &file.name));
    }
    let place = found.at;
    let sound = tokio::task::spawn_blocking(move || voice::of(std::fs::read(place).ok()?));
    let sound = sound.await.ok().flatten();
    let sound = sound.ok_or_else(|| Refusal::at(at, "Choose a WAV or OGG file."))?;
    match wrong_greeting(sound.seconds) {
        Some(why) => Err(why),
        None => Ok(Heard(found.file.name, sound)),
    }
}

/// Keeps the recording with the files of WhatsApp, hands it to Meta, and gives Meta's id.
async fn hand_over(
    work: &Work,
    number: &WhatsAppNumber,
    Heard(name, sound): &Heard,
) -> Result<(FileRef, String), Vec<Refusal>> {
    let workspace = work.shared.folder().map(PathBuf::from).unwrap_or_default();
    let name = name.rsplit_once('.').map_or(&**name, |name| name.0);
    let name = format!("{name}.ogg");
    let place = files::new_place(&workspace);
    let (folder, path) = place.map_err(|error| broke(error.into()))?;
    let at = folder.join(&name);
    std::fs::write(&at, &sound.bytes).map_err(|error| broke(error.into()))?;
    let file = FileRef {
        path: Some(format!("{path}/{name}")),
        name,
        mime: "audio/ogg; codecs=opus".to_string(),
        size: sound.bytes.len() as u64,
        ..FileRef::default()
    };
    let told = async {
        let (meta, id) = at_meta(work, number)?;
        let named = (&*file.name, "audio/ogg");
        meta.upload(id, &at, named, Some(GREETING_USE)).await
    };
    let id = told.await.map_err(|no| vec![no.refusal()])?;
    Ok((file, id))
}
