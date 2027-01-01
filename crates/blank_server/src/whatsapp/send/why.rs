//! Why a message didn't get through, in the words that stand under it, and from when it may
//! be sent once more.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber, WhatsAppTemplate,
};
use blank_whatsapp::{
    Clock, SystemNews,
    failures::NotDelivered,
    refusals::{business, chats, templates},
};

use super::person::line;
use crate::{shared::Shared, whatsapp::account::paying};

/// How many replies a month Meta sends for nothing.
const FREE_REPLIES: u64 = 1_000;

/// Meta's numbers for a changed security code, and for too many people in a day.
const CODE_CHANGED: i64 = 137_000;
const TOO_MANY_PEOPLE: i64 = 131_048;

pub(in crate::whatsapp) struct Why {
    /// Missing when Blank has no words for it, and Meta's own are the best there are.
    pub(in crate::whatsapp) words: Option<String>,
    /// Missing when the same message can't get through later either.
    pub(in crate::whatsapp) again_at: Option<i64>,
}

/// Meta's number for a Marketing template to somebody who stopped offers, and for a message
/// that was not sent because Meta isn't paid.
const OFFERS_STOPPED: i64 = 131_050;
const NOT_PAID: i64 = 131_042;

/// Keeps what a failure tells about a person or about the business: Meta says only like this
/// that they stopped offers, and that it isn't paid.
pub(in crate::whatsapp) async fn learn(
    shared: &Arc<Shared>,
    db: &Database,
    message: &WhatsAppMessage,
    number: i64,
    at: i64,
) {
    if number == OFFERS_STOPPED
        && let Err(error) = stopped(db, &message.chat, at).await
    {
        tracing::warn!(reason = %format!("{error:#}"), "a stop of offers was not kept");
    }
    if number == NOT_PAID {
        paying::refused(shared, message.template.is_none()).await;
    }
}

/// Learns from a message that Meta took at first and didn't deliver, and puts the better words
/// under it.
pub(in crate::whatsapp) async fn learn_later(
    shared: &Arc<Shared>,
    db: &Database,
    message: &WhatsAppMessage,
) -> anyhow::Result<()> {
    let not_paid = i32::try_from(NOT_PAID).ok();
    if message.state.as_deref() != Some("failed") || message.error != not_paid {
        return Ok(());
    }
    let at = message.failed_at.unwrap_or(message.at);
    learn(shared, db, message, NOT_PAID, at).await;
    let Some(words) = why(db, message, NOT_PAID, at).await.words else {
        return Ok(());
    };
    let change = move |row: &mut WhatsAppMessage| row.why = Some(words);
    let changed = db.change_whatsapp_row(WhatsAppBy::Blank, &[&message.id], change);
    changed.await.map(drop)
}

async fn stopped(db: &Database, chat: &str, at: i64) -> anyhow::Result<()> {
    let by = WhatsAppBy::Blank;
    let chat = db.whatsapp_row::<WhatsAppChat>(by, &[chat]).await?;
    let Some(chat) = chat.filter(|chat| chat.offers_stopped_at.is_none()) else {
        return Ok(());
    };
    let stop = move |chat: &mut WhatsAppChat| chat.offers_stopped_at = Some(at);
    db.change_whatsapp_row(by, &[&chat.id], stop).await?;
    db.add_whatsapp_row(by, line(&chat, SystemNews::OffersStopped))
        .await?;
    Ok(())
}

/// What `number` of Meta's means for a message that failed at this moment.
pub(in crate::whatsapp) async fn why(
    db: &Database,
    message: &WhatsAppMessage,
    number: i64,
    at: i64,
) -> Why {
    let reason = NotDelivered::of(number);
    let words = match reason.words() {
        Some(words) => Some(words.to_string()),
        None => looked_up(db, message, (reason, number), at)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(reason = %format!("{error:#}"), "why a message failed isn't known");
                None
            }),
    };
    Why {
        words,
        again_at: reason.again_after().map(|seconds| at + seconds),
    }
}

/// The words that need to know how the business, the number or the template stands.
async fn looked_up(
    db: &Database,
    message: &WhatsAppMessage,
    (reason, number): (NotDelivered, i64),
    at: i64,
) -> anyhow::Result<Option<String>> {
    let (by, clock) = (WhatsAppBy::Blank, Clock::of(Some(db.time_zone())));
    let refusal = match reason {
        NotDelivered::NoMoney => {
            let account = db.whatsapp_account(by).await?.unwrap_or_default();
            let pays_by = account.pays_by.as_deref();
            // How it paid before says nothing once Meta has nothing to charge.
            let no_card = account.no_card_at.is_some() || pays_by.is_none();
            match account.card_failed_at {
                Some(at) => business::card_failed(at, &clock),
                None if !no_card && pays_by == Some("money added") => business::money_used_up(),
                None if no_card && message.template.is_none() => {
                    business::card_needed(FREE_REPLIES, at, &clock)
                }
                None => business::no_way_to_pay(),
            }
        }
        NotDelivered::Locked => {
            let account = db.whatsapp_account(by).await?;
            let since = account.and_then(|account| account.locked_at);
            business::locked(since.unwrap_or(at), &clock)
        }
        NotDelivered::TemplateDisabled => {
            let (Some(name), Some(language)) = (&message.template, &message.language) else {
                return Ok(None);
            };
            let row = db.whatsapp_row::<WhatsAppTemplate>(by, &[name, language]);
            let row = row.await?.filter(|row| row.state == "disabled");
            templates::disabled(row.map_or(at, |row| row.state_at), &clock)
        }
        _ if number == CODE_CHANGED => chats::code_changed(at, &clock),
        _ if number == TOO_MANY_PEOPLE => {
            let row = db.whatsapp_row::<WhatsAppNumber>(by, &[&message.number]);
            let most = row.await?.and_then(|number| number.people_a_day);
            match most.and_then(|most| most.try_into().ok()) {
                Some(most) => chats::people_a_day(most),
                None => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(refusal.why))
}
