//! Calling a customer.

use blank_db::{WhatsAppBy, WhatsAppCall, WhatsAppChat, WhatsAppNumber};
use blank_whatsapp::{Clock, Refusal, refusals::chats};
use serde_json::{Value, json};

use super::{
    RINGING, ask,
    at_meta::recorded,
    moment,
    settings::{TRUSTED_FROM, field, known},
    step::not_on_a_call,
    told,
};
use crate::whatsapp::{
    account,
    functions::{Work, broke, not_allowed},
    meta::MetaError,
    send,
};

/// Meta doesn't know of a permission to call them.
const NOT_ALLOWED_TO_CALL: i64 = 138_006;

/// The number takes and makes no calls.
const TURNED_OFF: i64 = 138_000;

/// Calls the person of a chat with the offer of this computer, and gives the call's id. Meta
/// decides whether they may be called.
pub(super) async fn make(work: &Work, chat: &str, sound: String) -> Result<String, Vec<Refusal>> {
    let (db, by) = (&work.db, WhatsAppBy::Person);
    let chat: Option<WhatsAppChat> = db.whatsapp_row(by, &[chat]).await.map_err(broke)?;
    let chat = chat.filter(|chat| !chat.is_group);
    let chat = chat.ok_or_else(|| vec![Refusal::new("There is no chat with this id.")])?;
    let number = db.whatsapp_row(by, &[&chat.number]).await.map_err(broke)?;
    let number: WhatsAppNumber = number.ok_or_else(not_allowed)?;
    if !db
        .whatsapp_allows("whatsapp.calls", "INSERT")
        .await
        .map_err(broke)?
    {
        return Err(not_allowed());
    }
    let clock = Clock::of(Some(db.time_zone()));
    if let Some(why) = in_the_way(&number, &clock) {
        return Err(vec![why]);
    }
    if number.phone_system.is_some() {
        return Err(vec![chats::calls_in_the_phone_system(&number.name)]);
    }
    if let Some(at) = chat.blocked_at {
        return Err(vec![chats::blocked(at, &number.name, &clock)]);
    }

    let calls = &work.shared.whatsapp.calls;
    let _alone = calls.making.lock().await;
    not_on_a_call(work).await?;
    let mut with = send::to(&chat).ok_or_else(|| vec![chats::not_on_whatsapp()])?;
    with.remove("recipient_type");
    with.insert("action".into(), "connect".into());
    with.insert(
        "session".into(),
        json!({ "sdp_type": "offer", "sdp": sound }),
    );
    with.extend(recorded(&known(&number, &clock, moment())));
    let meta_id = match connect(work, &number, with.into()).await {
        Ok(meta_id) => meta_id,
        Err(no) => {
            let why = match &no {
                MetaError::No(no) if no.number == NOT_ALLOWED_TO_CALL => {
                    may_not_call(work, &chat).await?;
                    chats::calls_not_allowed()
                }
                MetaError::No(no) if no.number == TURNED_OFF => {
                    chats::calls_turned_off(&number.name)
                }
                _ => no.refusal(),
            };
            return Err(vec![why]);
        }
    };
    let row = WhatsAppCall {
        chat: chat.id,
        number: number.name.clone(),
        state: RINGING.to_string(),
        login: Some(work.person.login().to_string()),
        taken_by: work.name().await,
        meta_id: Some(meta_id),
        ..WhatsAppCall::default()
    };
    match db.add_whatsapp_row(by, row.clone()).await {
        Ok(row) => {
            told(&work.shared, &row);
            calls.began.notify_one();
            Ok(row.id)
        }
        Err(error) => {
            // Nobody could end a call that isn't in the list.
            let _ = ask(&work.shared, &row, "terminate", json!({})).await;
            Err(broke(error))
        }
    }
}

/// What stops every call from a number, whoever is called.
pub(in crate::whatsapp) fn in_the_way(number: &WhatsAppNumber, clock: &Clock) -> Option<Refusal> {
    let name = &number.name;
    if number.on_phone {
        return Some(chats::calls_on_the_phone());
    }
    if let Some(why) = account::disconnected(number, clock) {
        return Some(why);
    }
    if let Some(most) = number.people_a_day.filter(|most| *most < TRUSTED_FROM) {
        return Some(chats::no_calls_yet(most.try_into().unwrap_or_default()));
    }
    if field(&number.calls, "on") == Some(false) {
        return Some(chats::calls_turned_off(name));
    }
    let until = number.calls_stopped_until.filter(|until| *until > moment());
    until.map(|until| chats::calls_stopped(name, until, clock))
}

/// Asks Meta to call them, and gives its id of the call.
async fn connect(work: &Work, number: &WhatsAppNumber, with: Value) -> Result<String, MetaError> {
    let said = send::post_to(&work.shared, number, "calls", &with).await?;
    let meta_id = said["calls"][0]["id"].as_str();
    meta_id.map(str::to_string).ok_or(MetaError::NoAnswer)
}

/// Keeps that they have to be asked before the next call.
async fn may_not_call(work: &Work, chat: &WhatsAppChat) -> Result<(), Vec<Refusal>> {
    let changed =
        work.db
            .change_whatsapp_row::<WhatsAppChat>(WhatsAppBy::Blank, &[&chat.id], |chat| {
                chat.may_call_until = None;
            });
    changed.await.map(drop).map_err(broke)
}
