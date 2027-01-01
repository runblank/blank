//! Telling windows that something in WhatsApp changed.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use blank_db::Database;
use blank_protocol::{
    Notice,
    whatsapp::{Part, WhatsAppNews},
};

use crate::{person::Person, shared::Shared};

/// How long a change waits for others that come with it.
const GATHER: Duration = Duration::from_millis(40);

/// The shortest time between two notices.
const APART: Duration = Duration::from_millis(500);

/// What changed since the last notice.
#[derive(Default)]
pub(super) struct News(Mutex<Gathered>);

#[derive(Default)]
struct Gathered {
    parts: BTreeSet<Part>,
    chat: Chats,
    /// Somebody already waits to send the notice.
    on_its_way: bool,
    last: Option<Instant>,
}

/// Which chats changed.
#[derive(Default, Debug, PartialEq, Eq)]
enum Chats {
    #[default]
    None,
    One(String),
    Several,
}

impl Gathered {
    fn add(&mut self, parts: &[Part], chat: Option<&str>) {
        self.parts.extend(parts);
        let about_chats = parts
            .iter()
            .any(|part| matches!(part, Part::Chats | Part::Messages));
        self.chat = match (std::mem::take(&mut self.chat), chat) {
            (Chats::None, Some(chat)) => Chats::One(chat.to_string()),
            (Chats::One(known), Some(chat)) if known == chat => Chats::One(known),
            (known, None) if !about_chats => known,
            _ => Chats::Several,
        };
    }

    fn take(&mut self) -> WhatsAppNews {
        WhatsAppNews {
            parts: std::mem::take(&mut self.parts).into_iter().collect(),
            chat: match std::mem::take(&mut self.chat) {
                Chats::One(chat) => Some(chat),
                Chats::None | Chats::Several => None,
            },
        }
    }
}

/// Says that these parts of WhatsApp changed, and the chat when it was one. Every window of
/// everybody who may see WhatsApp is told, once for all that changes within half a second.
pub(super) fn changed(shared: &Arc<Shared>, parts: &[Part], chat: Option<&str>) {
    let wait = {
        let mut news = lock(&shared.whatsapp.news);
        news.add(parts, chat);
        if std::mem::replace(&mut news.on_its_way, true) {
            return;
        }
        let rest = news.last.map(|last| APART.saturating_sub(last.elapsed()));
        rest.unwrap_or_default().max(GATHER)
    };
    let shared = shared.clone();
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        let news = {
            let mut news = lock(&shared.whatsapp.news);
            news.on_its_way = false;
            news.last = Some(Instant::now());
            news.take()
        };
        tell(&shared, news).await;
    });
}

fn lock(news: &News) -> std::sync::MutexGuard<'_, Gathered> {
    news.0.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn tell(shared: &Shared, news: WhatsAppNews) {
    for person in shared.live_people() {
        let Some(db) = person.database() else {
            continue;
        };
        if may_see(&person, &db).await {
            person.tell(Notice::WhatsApp(news.clone()));
        }
    }
}

/// Whether somebody is told. The admin sees everything, also that the last number has gone.
async fn may_see(person: &Person, db: &Database) -> bool {
    let sees = db.whatsapp_allows("whatsapp.numbers", "SELECT");
    person.admin() || sees.await.unwrap_or(false)
}

/// What a window is told that missed some notices: everything may have changed.
pub(super) async fn everything(person: &Person) -> Option<Notice> {
    let db = person.database()?;
    may_see(person, &db).await.then(|| {
        Notice::WhatsApp(WhatsAppNews {
            parts: Part::ALL.to_vec(),
            chat: None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_named_only_when_no_other_changed() {
        let mut news = Gathered::default();
        news.add(&[Part::Messages], Some("c_1"));
        news.add(&[Part::Templates], None);
        news.add(&[Part::Chats, Part::Messages], Some("c_1"));
        let told = news.take();
        assert_eq!(told.parts, [Part::Chats, Part::Messages, Part::Templates]);
        assert_eq!(told.chat.as_deref(), Some("c_1"));

        news.add(&[Part::Messages], Some("c_1"));
        news.add(&[Part::Messages], Some("c_2"));
        news.add(&[Part::Messages], Some("c_2"));
        assert_eq!(news.take().chat, None);

        news.add(&[Part::Messages], Some("c_1"));
        news.add(&[Part::Chats], None);
        assert_eq!(news.take().chat, None);
    }
}
