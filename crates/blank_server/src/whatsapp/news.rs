//! Telling windows that something in WhatsApp changed.

use std::{
    collections::{BTreeMap, BTreeSet},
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
    changed: Changed,
    /// Somebody already waits to send the notice.
    on_its_way: bool,
    last: Option<Instant>,
}

/// What is different: for everybody who sees a number, and in single chats by their id.
#[derive(Default)]
struct Changed {
    parts: BTreeSet<Part>,
    chats: BTreeMap<String, BTreeSet<Part>>,
}

impl Changed {
    fn add(&mut self, parts: &[Part], chat: Option<&str>) {
        let known = match chat {
            Some(chat) => self.chats.entry(chat.to_string()).or_default(),
            None => &mut self.parts,
        };
        known.extend(parts);
    }

    /// What somebody is told who sees some of the chats: nothing when that is not about them.
    /// A chat is named only when no other changed.
    fn told(&self, everywhere: bool, sees: impl Fn(&str) -> bool) -> Option<WhatsAppNews> {
        let mut parts = self.parts.clone();
        if !everywhere {
            parts.clear();
        }
        let any_chat = parts
            .iter()
            .any(|part| matches!(part, Part::Chats | Part::Messages));
        let mut seen = self.chats.iter().filter(|(chat, _)| sees(chat));
        let first = seen.next();
        parts.extend(first.into_iter().flat_map(|(_, parts)| parts));
        let mut others = false;
        for (_, more) in seen {
            others = true;
            parts.extend(more);
        }
        let only = first.filter(|_| !others && !any_chat);
        (!parts.is_empty()).then(|| WhatsAppNews {
            parts: parts.into_iter().collect(),
            chat: only.map(|(chat, _)| chat.clone()),
        })
    }
}

/// Says that these parts of WhatsApp changed, and the chat when it was one. Every window of
/// everybody who sees that chat is told, or of everybody who sees a number when it is about
/// no chat, once for all that changes within half a second.
pub(super) fn changed(shared: &Arc<Shared>, parts: &[Part], chat: Option<&str>) {
    let wait = {
        let mut news = lock(&shared.whatsapp.news);
        news.changed.add(parts, chat);
        if std::mem::replace(&mut news.on_its_way, true) {
            return;
        }
        let rest = news.last.map(|last| APART.saturating_sub(last.elapsed()));
        rest.unwrap_or_default().max(GATHER)
    };
    let shared = shared.clone();
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        let changed = {
            let mut news = lock(&shared.whatsapp.news);
            news.on_its_way = false;
            news.last = Some(Instant::now());
            std::mem::take(&mut news.changed)
        };
        tell(&shared, changed).await;
    });
}

fn lock(news: &News) -> std::sync::MutexGuard<'_, Gathered> {
    news.0.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn tell(shared: &Shared, changed: Changed) {
    for person in shared.live_people() {
        let Some(db) = person.database() else {
            continue;
        };
        let news = if person.admin() {
            changed.told(true, |_| true)
        } else {
            let everywhere = !changed.parts.is_empty() && may_see(&person, &db).await;
            let chats = changed.chats.keys().cloned().collect();
            // Somebody without a right on chats sees none.
            let seen = db.whatsapp_chats_seen(chats).await.unwrap_or_default();
            changed.told(everywhere, |chat| seen.contains(chat))
        };
        if let Some(news) = news {
            person.tell(Notice::WhatsApp(news));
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
        let told = |news: &Changed| news.told(true, |_| true).unwrap();
        let mut news = Changed::default();
        news.add(&[Part::Messages], Some("c_1"));
        news.add(&[Part::Templates], None);
        news.add(&[Part::Chats, Part::Messages], Some("c_1"));
        let parts = [Part::Chats, Part::Messages, Part::Templates];
        assert_eq!(told(&news).parts, parts);
        assert_eq!(told(&news).chat.as_deref(), Some("c_1"));

        news.add(&[Part::Calls], Some("c_2"));
        assert_eq!(told(&news).chat, None);
        // Somebody who sees only one of the two hears nothing of the other.
        let one = news.told(false, |chat| chat == "c_2").unwrap();
        assert_eq!(one.parts, [Part::Calls]);
        assert_eq!(one.chat.as_deref(), Some("c_2"));
        assert!(news.told(false, |_| false).is_none());

        let mut news = Changed::default();
        news.add(&[Part::Messages], Some("c_1"));
        news.add(&[Part::Chats], None);
        assert_eq!(told(&news).chat, None);
    }
}
