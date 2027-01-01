//! Lets customers see that somebody here writes to them.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use blank_db::{Database, WhatsAppBy, WhatsAppChat, WhatsAppNumber};
use serde_json::json;

use super::post;
use crate::shared::{Shared, unix_secs};

/// WhatsApp shows it for 25 seconds, or until a message comes.
const SHOWN: Duration = Duration::from_secs(20);

/// Since when it is shown in each chat.
#[derive(Default)]
pub(in crate::whatsapp) struct Typing(Mutex<HashMap<String, Instant>>);

impl Typing {
    /// Whether it has to be shown anew.
    fn begins(&self, chat: &str) -> bool {
        let (mut all, now) = (self.chats(), Instant::now());
        all.retain(|_, since| now.duration_since(*since) < SHOWN);
        let begins = !all.contains_key(chat);
        all.entry(chat.to_string()).or_insert(now);
        begins
    }

    /// A message goes to this chat.
    pub(super) fn over(&self, chat: Option<&str>) {
        chat.and_then(|chat| self.chats().remove(chat));
    }

    fn chats(&self) -> std::sync::MutexGuard<'_, HashMap<String, Instant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Somebody types in a chat. Nobody waits for it, and nothing is lost when it can't be shown.
pub(in crate::whatsapp) async fn typing(shared: &Shared, db: &Database, chat: &str) {
    if shared.whatsapp.typing.begins(chat) {
        show(shared, db, chat).await;
    }
}

async fn show(shared: &Shared, db: &Database, id: &str) -> Option<()> {
    let by = WhatsAppBy::Person;
    if !db
        .whatsapp_allows("whatsapp.messages", "INSERT")
        .await
        .ok()?
    {
        return None;
    }
    let chat: WhatsAppChat = db.whatsapp_row(by, &[id]).await.ok()??;
    let open = chat.can_write_until.unwrap_or(0) > unix_secs() as i64;
    if chat.is_group || chat.blocked_at.is_some() || !open {
        return None;
    }
    let number: WhatsAppNumber = db.whatsapp_row(by, &[&chat.number]).await.ok()??;
    let newest = db.whatsapp_newest_of_customer(id).await.ok()??;
    // Meta takes it only together with the news that their message was read.
    let said = json!({
        "messaging_product": "whatsapp",
        "status": "read",
        "message_id": newest,
        "typing_indicator": { "type": "text" },
    });
    post(shared, &number, &said).await.ok().map(drop)
}
