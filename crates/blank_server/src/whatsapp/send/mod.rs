//! Handing a message to Meta when it is its turn, and keeping what Meta said.

use std::{sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::Content;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    meta::{Meta, MetaError, MetaNo},
    news,
    outbox::Went,
};
use crate::shared::{Shared, unix_secs};

#[allow(dead_code)]
mod ask;
mod why;

pub(super) use why::{Why, why};

/// Sends one message that stands in the table as `sending`.
pub(super) async fn send(shared: &Arc<Shared>, message: &str) -> Went {
    match take(shared, message).await {
        Ok(went) => went,
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "a WhatsApp message was not sent");
            Went::Over
        }
    }
}

async fn take(shared: &Arc<Shared>, id: &str) -> anyhow::Result<Went> {
    let Some(db) = shared.database() else {
        return Ok(Went::Over);
    };
    let by = WhatsAppBy::Blank;
    let Some(message) = db.whatsapp_row::<WhatsAppMessage>(by, &[id]).await? else {
        return Ok(Went::Over);
    };
    if message.state.as_deref() != Some("sending") {
        return Ok(Went::Over);
    }
    let answered = match &message.answers {
        Some(id) => db.whatsapp_row::<WhatsAppMessage>(by, &[id]).await?,
        None => None,
    };
    let chat = db
        .whatsapp_row::<WhatsAppChat>(by, &[&message.chat])
        .await?;
    let number = db
        .whatsapp_row::<WhatsAppNumber>(by, &[&message.number])
        .await?;
    let (Some(chat), Some(number)) = (chat, number) else {
        return Ok(Went::Over);
    };
    let said = match body(&message, answered.as_ref(), &chat) {
        Some(body) => post(shared, &number, &body).await,
        None => Err(MetaError::NotReached),
    };
    if let Err(MetaError::No(no)) = &said
        && let Some(later) = later(no)
    {
        return Ok(later);
    }
    let now = unix_secs() as i64;
    let why = match &said {
        Err(MetaError::No(no)) => Some(why(&db, &message, no.number, now).await),
        _ => None,
    };
    let kept = db.change_whatsapp_row::<WhatsAppMessage>(by, &[id], move |row| {
        keep(row, said, why, now);
    });
    kept.await?;
    news::changed(shared, &[Part::Messages, Part::Chats], Some(&chat.id));
    Ok(Went::Over)
}

/// Asks Meta to send something from a number.
pub(super) async fn post(
    shared: &Shared,
    number: &WhatsAppNumber,
    body: &Value,
) -> Result<Value, MetaError> {
    post_to(shared, number, "messages", body).await
}

/// Asks Meta for one of the things a number can do, such as `messages`.
async fn post_to(
    shared: &Shared,
    number: &WhatsAppNumber,
    what: &str,
    body: &Value,
) -> Result<Value, MetaError> {
    let (Some(account), Some(number)) = (&number.account_id, &number.meta_id) else {
        return Err(MetaError::NoKey);
    };
    Meta::of(shared, account)?
        .ask(Method::POST, &format!("{number}/{what}"), body)
        .await
}

/// The beginning of everything that goes to a chat: to whom. `None` when Meta has no name
/// for them.
pub(super) fn to(chat: &WhatsAppChat) -> Option<Map<String, Value>> {
    let mut body = Map::new();
    body.insert("messaging_product".into(), "whatsapp".into());
    let kind = if chat.is_group { "group" } else { "individual" };
    body.insert("recipient_type".into(), kind.into());
    match (&chat.phone, &chat.meta_id) {
        (Some(phone), _) if !chat.is_group => body.insert("to".into(), phone.clone().into()),
        (_, Some(id)) if chat.is_group => body.insert("to".into(), id.clone().into()),
        // Somebody with only a username is known to Meta by an id.
        (None, Some(id)) => body.insert("recipient".into(), id.clone().into()),
        _ => return None,
    };
    Some(body)
}

/// What Meta is asked with to send this message.
fn body(
    message: &WhatsAppMessage,
    answered: Option<&WhatsAppMessage>,
    chat: &WhatsAppChat,
) -> Option<Value> {
    let mut body = to(chat)?;
    let content = serde_json::to_value(&message.content).ok()?;
    match serde_json::from_value(content).ok()? {
        Content::Text { text } => {
            body.insert("type".into(), "text".into());
            body.insert("text".into(), json!({ "body": text, "preview_url": true }));
        }
        _ => return None,
    }
    if let Some(id) = answered.and_then(|answered| answered.meta_id.as_ref()) {
        body.insert("context".into(), json!({ "message_id": id }));
    }
    Some(body.into())
}

/// How long to wait when Meta only wants fewer messages.
fn later(no: &MetaNo) -> Option<Went> {
    let (seconds, whole_number) = match no.number {
        // Too many from this number in a second.
        130429 => (1, true),
        // Too many to this person.
        131056 => (6, false),
        // Too many of everything from the account.
        4 | 80007 => (60, true),
        _ => return None,
    };
    Some(Went::Later {
        after: Duration::from_secs(seconds),
        whole_number,
    })
}

/// Keeps what Meta said on the message, unless news of it came first.
fn keep(row: &mut WhatsAppMessage, said: Result<Value, MetaError>, why: Option<Why>, now: i64) {
    if row.state.as_deref() != Some("sending") {
        return;
    }
    match said {
        Ok(said) => {
            let sent = &said["messages"][0];
            let held = sent["message_status"] == "held_for_quality_assessment";
            row.state = Some(if held { "held" } else { "accepted" }.to_string());
            row.meta_id = sent["id"].as_str().map(str::to_string);
        }
        Err(error) => {
            row.state = Some("failed".to_string());
            row.failed_at = Some(now);
            if let MetaError::No(no) = error {
                let (words, again_at) = why.map_or((None, None), |why| (why.words, why.again_at));
                row.error = i32::try_from(no.number).ok();
                row.why = words.or_else(|| Some(no.why()));
                row.try_again_at = again_at;
            }
        }
    }
}

/// Tells Meta that somebody read a customer's message, which is how the customer sees it.
/// Nobody waits for it, and nothing is lost when Meta isn't reached.
pub(super) async fn read(shared: &Shared, db: &Database, chat: &str, newest: &str) {
    let by = WhatsAppBy::Person;
    let Ok(Some(chat)) = db.whatsapp_row::<WhatsAppChat>(by, &[chat]).await else {
        return;
    };
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&chat.number]).await;
    if let Ok(Some(number)) = number {
        let product = "whatsapp";
        let said = json!({ "messaging_product": product, "status": "read", "message_id": newest });
        post(shared, &number, &said).await.ok();
    }
}
