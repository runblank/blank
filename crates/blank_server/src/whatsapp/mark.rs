//! The team's reaction to a message, and the messages pinned in a group.
//!
//! Every function goes the same way: check everything, stop there when it is only to be
//! checked, write as the person, ask Meta, and say which parts changed.

use blank_db::{WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Done, MarkAction, MarkMessage, Refusal, refusals::chats::too_old_to_react,
    rules::groups::MOST_PINNED,
};
use serde_json::{Value, json};

use super::{
    functions::{Answer, Came, Step, Work, broke, not_allowed, nothing_stops},
    meta::MetaError,
    news, send,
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

pub(super) async fn mark_message(
    work: &Work,
    with: MarkMessage,
    step: Step,
) -> Answer<MarkMessage> {
    let mark = mark_of(&with).map_err(|wrong| vec![wrong])?;
    let about = About::read(work, &with.message).await?;
    let warned = nothing_stops(check(&about, &mark))?;
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    // It is written first, so that Postgres says no before the customer sees anything.
    let (person, said) = (work.name().await, said(&about.message, &mark));
    let before = about.message.clone();
    if !about
        .change(work, WhatsAppBy::Person, move |row| put(row, &mark, person))
        .await?
    {
        return Err(not_allowed());
    }
    if let Err(no) = about.tell_meta(work, said).await {
        let back = move |row: &mut WhatsAppMessage| put_back(row, before);
        about.change(work, WhatsAppBy::Blank, back).await?;
        return Err(vec![no.refusal()]);
    }
    about.unpin_the_oldest(work).await?;
    let parts = [Part::Messages, Part::Chats];
    news::changed(&work.shared, &parts, Some(&about.message.chat));
    Ok((Came::Done(Done {}), warned))
}

/// Everything that is wrong with marking a message like this.
fn check(About { message, chat, .. }: &About, mark: &Mark) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if message.meta_id.is_none() || message.deleted_at.is_some() {
        wrong.push(no_message(&message.id));
    }
    match mark {
        Mark::React(_) | Mark::TakeOff if message.at < unix_secs() as i64 - OLDEST => {
            wrong.push(too_old_to_react());
        }
        Mark::Pin(_) | Mark::Unpin if !chat.is_group => {
            wrong.push(Refusal::new("Only a message in a group can be pinned."));
        }
        _ => {}
    }
    wrong
}

fn no_message(id: &str) -> Refusal {
    Refusal::new(format!("There is no message {id}."))
}

/// What Meta is told: the kind of the message and what it holds. A reaction without an
/// emoji takes off the one that is there.
fn said(message: &WhatsAppMessage, mark: &Mark) -> (&'static str, Value) {
    let id = &message.meta_id;
    match mark {
        Mark::React(emoji) => ("reaction", json!({ "message_id": id, "emoji": emoji })),
        Mark::TakeOff => ("reaction", json!({ "message_id": id, "emoji": "" })),
        Mark::Pin(days) => {
            let pin = json!({ "type": "pin", "message_id": id, "expiration_days": days });
            ("pin", pin)
        }
        Mark::Unpin => ("pin", json!({ "type": "unpin", "message_id": id })),
    }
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

/// Makes the marks of the team what they were. What a customer did meanwhile stays.
fn put_back(row: &mut WhatsAppMessage, before: WhatsAppMessage) {
    row.reactions.retain(of_customer);
    let ours = before
        .reactions
        .0
        .into_iter()
        .filter(|kept| !of_customer(kept));
    row.reactions.extend(ours);
    (row.pinned_at, row.pinned_until) = (before.pinned_at, before.pinned_until);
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
