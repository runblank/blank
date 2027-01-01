//! Handing a message to Meta when it is its turn, and keeping what Meta said.

use std::{sync::Arc, time::Duration};

use blank_db::{Database, StoredObject, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::refusals::ONE_DAY;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    calls,
    meta::{Meta, MetaError, MetaNo},
    news,
    outbox::Went,
    pages,
};
use crate::shared::{Shared, unix_secs};

mod add;
mod again;
mod ask;
mod draft;
mod group_link;
pub(crate) mod lost;
mod maps;
mod message;
mod order;
mod pay_to;
mod payment;
mod people;
mod person;
mod products;
mod put;
mod stands;
mod syncing;
mod template;
mod to_call;
mod typing;
mod values;
mod whom;
mod why;

pub(super) use again::send_again;
use ask::Going;
pub(super) use group_link::send_group_link;
pub(super) use message::send_message;
pub(super) use order::change_order;
pub(super) use pay_to::{accounts, called, no_order};
pub(super) use payment::ask_for_payment;
pub(super) use people::{count_again, people_left};
pub(super) use person::change_person;
pub(super) use products::{for_sale, in_catalog};
pub(super) use put::{LONGEST_WAIT, LOOKS_EVERY, Sent};
pub(super) use stands::{Stands, Stops};
pub(super) use syncing::Syncing;
pub(super) use template::{find as find_template, send_template};
pub(super) use to_call::ask_to_call;
pub(super) use typing::{Typing, typing};
pub(super) use values::look_up;
pub(super) use whom::{name_in_lists, which_number};
pub(super) use why::{Why, learn, learn_later, why};

/// Meta's number for an offer whose template it is still making ready.
const NOT_READY: i64 = 134_101;

/// Meta's numbers for a message it didn't even look at: it is out of service for a moment, or
/// the key doesn't work any more. The same message can go again.
const NOT_LOOKED_AT: [i64; 7] = [0, 1, 2, 190, 131_000, 131_016, 133_004];

/// How long the messages of campaigns wait when Meta can't be reached.
const NOT_REACHED: Duration = Duration::from_secs(30);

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
    let Some(mut message) = db.whatsapp_row::<WhatsAppMessage>(by, &[id]).await? else {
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
    let left_out = products::leave_out(&db, &mut message).await?;
    let going = Going {
        message,
        answered,
        chat,
        number,
    };
    let said = match going.hand_in(shared, &db).await {
        Err(MetaError::No(no)) if NOT_LOOKED_AT.contains(&no.number) => Err(MetaError::NotReached),
        said => said,
    };
    let template = (going.message.template.as_ref()).zip(going.message.language.as_ref());
    let syncing = &shared.whatsapp.syncing;
    if let (Ok(_), Some(template)) = (&said, template) {
        syncing.is_ready(template);
    }
    let is_awaited = || {
        let now = unix_secs() as i64;
        template.is_some_and(|template| syncing.is_awaited(template, now))
    };
    let sent = left_out.map(|said| (said, going.message.content.clone()));
    if let Err(MetaError::NoAnswer) = &said {
        may_have_arrived(&db, &going.message, sent).await?;
        return Ok(Went::Over);
    }
    let again = match &said {
        // Nobody sees one among many that didn't go out, so it goes again by itself, for a day.
        _ if going.message.campaign.is_some()
            && unix_secs() as i64 - going.message.at > ONE_DAY =>
        {
            None
        }
        Err(MetaError::NotReached | MetaError::NoKey) if going.message.campaign.is_some() => {
            Some(Went::Later {
                after: NOT_REACHED,
                whole_number: false,
            })
        }
        Err(MetaError::No(no)) => later(no, is_awaited),
        _ => None,
    };
    if let Some(again) = again {
        let waits = db.whatsapp_message_not_handed(id).await?;
        return Ok(if waits { again } else { Went::Over });
    }
    let now = unix_secs() as i64;
    let why = match &said {
        Err(MetaError::No(no)) => {
            learn(shared, &db, &going.message, no.number, now).await;
            Some(why(&db, &going.message, no.number, now).await)
        }
        _ => None,
    };
    let kept = db.change_whatsapp_row::<WhatsAppMessage>(by, &[id], move |row| {
        keep(row, said, why, now);
        if let Some((why, content)) = sent.filter(|_| row.meta_id.is_some()) {
            (row.why, row.content) = (Some(why), content);
        }
    });
    let kept = kept.await?;
    if let Some(row) = kept.filter(|row| row.meta_id.is_some()) {
        calls::asked(&db, &row).await?;
        // What is written after the 24 hours goes out without a card.
        let open = going.chat.can_write_until.is_some_and(|until| until > now);
        if row.kind == "text" && (going.chat.is_group || open) {
            pages::went_out(shared, &row);
        }
    }
    let parts = [Part::Messages, Part::Chats];
    news::changed(shared, &parts, Some(&going.chat.id));
    if going.message.campaign.is_some() {
        news::changed(shared, &[Part::Campaigns], None);
        shared.whatsapp.campaigns.wake();
    }
    Ok(Went::Over)
}

/// The answer of Meta got lost, and the message may have arrived all the same. So it stays on its
/// way until Meta's news say how it went, or nothing comes for a while. `sent` is what it held
/// when something was left out of it, and what is said about that.
async fn may_have_arrived(
    db: &Database,
    message: &WhatsAppMessage,
    sent: Option<(String, StoredObject)>,
) -> anyhow::Result<()> {
    if let Some((why, content)) = sent {
        let keep = move |row: &mut WhatsAppMessage| {
            (row.why, row.content) = (Some(why), content);
        };
        db.change_whatsapp_row(WhatsAppBy::Blank, &[&message.id], keep)
            .await?;
    }
    calls::asked(db, message).await
}

/// Asks Meta to send something from a number.
pub(super) async fn post(
    shared: &Shared,
    number: &WhatsAppNumber,
    body: &Value,
) -> Result<Value, MetaError> {
    post_to(shared, number, "messages", body).await
}

/// Hands Meta something for one of the things a number can do, such as `messages`.
pub(super) async fn post_to(
    shared: &Shared,
    number: &WhatsAppNumber,
    what: &str,
    body: &Value,
) -> Result<Value, MetaError> {
    ask_number(shared, number, Method::POST, what, body).await
}

async fn ask_number(
    shared: &Shared,
    number: &WhatsAppNumber,
    method: Method,
    what: &str,
    body: &Value,
) -> Result<Value, MetaError> {
    let (Some(account), Some(number)) = (&number.account_id, &number.meta_id) else {
        return Err(MetaError::NoKey);
    };
    Meta::of(shared, account)?
        .ask(method, &format!("{number}/{what}"), body)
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

/// How long to wait when Meta only wants fewer messages, or isn't ready yet.
fn later(no: &MetaNo, is_awaited: impl FnOnce() -> bool) -> Option<Went> {
    let (seconds, whole_number) = match no.number {
        // Too many from this number in a second.
        130429 => (1, true),
        // Too many to this person.
        131056 => (6, false),
        // Too many of everything from the account.
        4 | 80007 => (60, true),
        NOT_READY if is_awaited() => (60, false),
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
