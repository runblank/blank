//! Puts messages into a chat as the person who sends them, and hands them to the queue.

use std::{
    collections::{HashMap, HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use blank_db::{Stored, WhatsAppBy, WhatsAppMessage};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Content, Refusal, refusals::chats::sent_already};
use serde_json::Value;

use super::whom::Whom;
use crate::whatsapp::{
    functions::{By, Work, broke},
    news,
    outbox::{self, Waiting},
};

/// How long an agent waits for Meta's answer, and how often it looks.
pub(in crate::whatsapp) const LONGEST_WAIT: Duration = Duration::from_secs(25);
pub(in crate::whatsapp) const LOOKS_EVERY: Duration = Duration::from_millis(250);

/// What the running requests of agents have sent already.
#[derive(Default)]
pub(in crate::whatsapp) struct Sent(Mutex<HashMap<i64, HashSet<u64>>>);

/// What tells one message of a request from another: to whom it goes and all it says.
pub(super) fn mark(whom: &Whom, holds: &impl serde::Serialize) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&whom.number.name, whom.who()).hash(&mut hasher);
    let holds = serde_json::to_string(holds).unwrap_or_default();
    holds.hash(&mut hasher);
    hasher.finish()
}

impl Sent {
    fn with<T>(&self, work: &Work, then: impl FnOnce(&mut HashSet<u64>) -> T) -> Option<T> {
        let By::Agent { turn } = work.by else {
            return None;
        };
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|other, _| *other == turn || work.shared.file_turn(*other).is_some());
        Some(then(all.entry(turn).or_default()))
    }

    /// Whether the same message went to the same person in this request.
    pub(super) fn knows(&self, work: &Work, mark: u64) -> Option<Refusal> {
        let known = self.with(work, |sent| sent.contains(&mark));
        known.unwrap_or_default().then(sent_already)
    }

    /// Takes a message for this request. Somebody else can't send the same meanwhile.
    pub(super) fn take(&self, work: &Work, mark: u64) -> Result<(), Vec<Refusal>> {
        match self.with(work, |sent| sent.insert(mark)) {
            Some(false) => Err(vec![sent_already()]),
            _ => Ok(()),
        }
    }

    /// It didn't go out after all.
    pub(super) fn forget(&self, work: &Work, mark: u64) {
        self.with(work, |sent| sent.remove(&mark));
    }
}

/// Puts these messages into the chat, which is made when there is none. They are written as
/// the person, so Postgres says no before the customer sees anything.
pub(super) async fn put(
    work: &Work,
    whom: &Whom,
    contents: Vec<Content>,
    more: impl Fn(&mut WhatsAppMessage),
) -> Result<Vec<WhatsAppMessage>, Vec<Refusal>> {
    let chat = match whom.chat.id.is_empty() {
        true => {
            let made = work.db.whatsapp_chat_of(whom.chat.clone()).await;
            made.map_err(broke)?.id
        }
        false => whom.chat.id.clone(),
    };
    let name = work.name().await;
    let rows = contents.into_iter().map(|content| {
        let holds = match serde_json::to_value(&content) {
            Ok(Value::Object(holds)) => holds,
            _ => serde_json::Map::new(),
        };
        let mut row = WhatsAppMessage {
            chat: chat.clone(),
            number: whom.number.name.clone(),
            sent_by: name.clone(),
            login: Some(work.person.login().to_string()),
            by_agent: work.by != By::Hand,
            kind: content.kind().to_string(),
            text: content.words().to_string(),
            file: content.files().first().and_then(|file| file.path.clone()),
            content: Stored(holds),
            state: Some("sending".to_string()),
            ..WhatsAppMessage::default()
        };
        more(&mut row);
        row
    });
    let rows = rows.collect();
    let rows = work.db.add_whatsapp_rows(WhatsAppBy::Person, rows).await;
    let rows: Vec<WhatsAppMessage> = rows.map_err(broke)?;
    hand_over(work, whom, &rows);
    Ok(rows)
}

/// Hands messages that stand in the table as `sending` to the queue of their number.
pub(super) fn hand_over(work: &Work, whom: &Whom, rows: &[WhatsAppMessage]) {
    let waiting = rows.iter().map(|row| Waiting {
        message: row.id.clone(),
        chat: row.chat.clone(),
        one_of_many: false,
    });
    outbox::hand_over(&work.shared, &whom.number, waiting);
    let chat = rows.first().map(|row| row.chat.as_str());
    work.shared.whatsapp.typing.over(chat);
    news::changed(&work.shared, &[Part::Messages, Part::Chats], chat);
    if rows.iter().any(is_about_an_order) {
        news::changed(&work.shared, &[Part::Payments], chat);
    }
}

/// The payment or the step of an order changes together with such a message.
fn is_about_an_order(row: &WhatsAppMessage) -> bool {
    let special = row
        .content
        .0
        .get("special")
        .and_then(|of| of["kind"].as_str());
    let kind = special.unwrap_or(&row.kind);
    matches!(kind, "payment" | "order_status")
}

/// How a message stands: at once for somebody who sees it in the chat, and for an agent once
/// Meta answered. What went wrong already is a warning beside it.
pub(super) async fn stands(
    work: &Work,
    row: WhatsAppMessage,
) -> Result<(WhatsAppMessage, Vec<Refusal>), Vec<Refusal>> {
    let mut row = row;
    if work.by != By::Hand {
        let begun = tokio::time::Instant::now();
        while row.state.as_deref() == Some("sending") && begun.elapsed() < LONGEST_WAIT {
            tokio::time::sleep(LOOKS_EVERY).await;
            let now = work.db.whatsapp_row(WhatsAppBy::Person, &[&row.id]).await;
            match now.map_err(broke)? {
                Some(now) => row = now,
                None => break,
            }
        }
    }
    let failed = row.state.as_deref() == Some("failed");
    let why = failed.then(|| row.why.clone().unwrap_or_else(|| NOT_SENT.to_string()));
    let warned = why.map(|why| Refusal::new(why).warning());
    Ok((row, warned.into_iter().collect()))
}

/// Meta never took it, so the same message can go again.
const NOT_SENT: &str = "Not sent";
