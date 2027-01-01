//! Why a message didn't get through, in the words that stand under it, and from when it may
//! be sent once more.

use blank_db::{Database, WhatsAppBy, WhatsAppMessage, WhatsAppNumber, WhatsAppTemplate};
use blank_whatsapp::{
    Clock,
    failures::NotDelivered,
    refusals::{business, chats, templates},
};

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
            let account = db.whatsapp_account(by).await?;
            match account.and_then(|account| account.pays_by).as_deref() {
                Some("money added") => business::money_used_up(),
                None if message.template.is_none() => {
                    business::card_needed(FREE_REPLIES, at, &clock)
                }
                _ => business::no_way_to_pay(),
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
