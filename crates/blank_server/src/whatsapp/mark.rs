//! The team's reaction to a message, and the messages pinned in a group.
//!
//! Every function goes the same way: check everything, stop there when it is only to be
//! checked, write as the person, ask Meta, and say which parts changed.

use blank_db::{WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber};
use blank_whatsapp::{MarkAction, MarkMessage, Refusal, rules::groups::MOST_PINNED};
use serde_json::{Value, json};

use super::{
    functions::{Work, broke},
    meta::MetaError,
    send,
};
use crate::shared::unix_secs;

/// The seconds after which Meta takes no reaction to a message any more.
const OLDEST: i64 = 30 * DAY;

const DAY: i64 = 24 * 60 * 60;

/// The reactions to choose from.
const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// For how many days a message can be pinned.
const PINNED_FOR: [u32; 3] = [1, 7, 30];

/// What happens to a message, with everything that is needed for it.
enum Mark {
    React(String),
    TakeOff,
    /// For so many days.
    Pin(u32),
    Unpin,
}

fn mark_of(with: &MarkMessage) -> Result<Mark, Refusal> {
    Ok(match with.action {
        MarkAction::React => {
            let emoji = with.emoji.clone().unwrap_or_default();
            if !REACTIONS.contains(&emoji.as_str()) {
                let why = format!("emoji is one of {}.", REACTIONS.join(", "));
                return Err(Refusal::at("emoji", why));
            }
            Mark::React(emoji)
        }
        MarkAction::TakeReactionOff => Mark::TakeOff,
        MarkAction::Pin => match with.days {
            Some(days) if PINNED_FOR.contains(&days) => Mark::Pin(days),
            _ => return Err(Refusal::at("days", "days is 1, 7 or 30.")),
        },
        MarkAction::Unpin => Mark::Unpin,
    })
}

fn no_message(id: &str) -> Refusal {
    Refusal::new(format!("There is no message {id}."))
}

/// Marks a message. There is at most one reaction of the team.
fn put(row: &mut WhatsAppMessage, mark: &Mark, by: Option<String>) {
    let now = unix_secs() as i64;
    match mark {
        Mark::React(emoji) => {
            row.reactions.retain(of_customer);
            row.reactions
                .push(json!({ "emoji": emoji, "from_customer": false, "by": by }));
        }
        Mark::TakeOff => row.reactions.retain(of_customer),
        Mark::Pin(days) => {
            row.pinned_at = Some(now);
            row.pinned_until = Some(now + i64::from(*days) * DAY);
        }
        Mark::Unpin => (row.pinned_at, row.pinned_until) = (None, None),
    }
}

fn of_customer(reaction: &Value) -> bool {
    reaction["from_customer"] == true
}

/// The message, and where it is.
struct About {
    message: WhatsAppMessage,
    chat: WhatsAppChat,
    number: WhatsAppNumber,
}

impl About {
    async fn read(work: &Work, id: &str) -> Result<About, Vec<Refusal>> {
        let by = WhatsAppBy::Person;
        let message = work.db.whatsapp_row::<WhatsAppMessage>(by, &[id]);
        let Some(message) = message.await.map_err(broke)? else {
            return Err(vec![no_message(id)]);
        };
        let chat = work.db.whatsapp_row(by, &[&message.chat]);
        let number = work.db.whatsapp_row(by, &[&message.number]);
        match (chat.await.map_err(broke)?, number.await.map_err(broke)?) {
            (Some(chat), Some(number)) => Ok(About {
                message,
                chat,
                number,
            }),
            _ => Err(vec![no_message(id)]),
        }
    }

    /// Changes the message. Says whether it was there.
    async fn change(
        &self,
        work: &Work,
        by: WhatsAppBy,
        change: impl FnOnce(&mut WhatsAppMessage) + Send + 'static,
    ) -> Result<bool, Vec<Refusal>> {
        let changed = work.db.change_whatsapp_row(by, &[&self.message.id], change);
        Ok(changed.await.map_err(broke)?.is_some())
    }

    async fn tell_meta(
        &self,
        work: &Work,
        (kind, said): (&'static str, Value),
    ) -> Result<(), MetaError> {
        let mut body = send::to(&self.chat).ok_or(MetaError::NotReached)?;
        body.insert("type".into(), kind.into());
        body.insert(kind.into(), said);
        send::post(&work.shared, &self.number, &body.into()).await?;
        Ok(())
    }

    /// WhatsApp itself takes the oldest off when more than three are pinned.
    async fn unpin_the_oldest(&self, work: &Work) -> Result<(), Vec<Refusal>> {
        if !self.chat.is_group {
            return Ok(());
        }
        let pinned = work
            .db
            .whatsapp_pinned(&self.chat.id)
            .await
            .map_err(broke)?;
        for old in pinned.into_iter().skip(MOST_PINNED) {
            let off = |row: &mut WhatsAppMessage| put(row, &Mark::Unpin, None);
            let key = [old.id.as_str()];
            let changed = work.db.change_whatsapp_row(WhatsAppBy::Blank, &key, off);
            changed.await.map_err(broke)?;
        }
        Ok(())
    }
}
