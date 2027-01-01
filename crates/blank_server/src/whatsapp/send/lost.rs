//! Messages that were handed to Meta and whose answer got lost. Meta may have them, and then its
//! news say so. Only what it says nothing about for a while wasn't sent.

use std::{sync::Arc, time::Duration};

use blank_db::Database;
use blank_protocol::whatsapp::Part;
use blank_whatsapp::refusals::ONE_DAY;

use crate::{shared::Shared, whatsapp::news};

/// How long Meta has to say something about a message of a chat, where somebody waits to send it
/// again, in seconds. One of a campaign has a day.
const WAITS: u64 = 5 * 60;

/// Gives up on what Meta says nothing about, as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    while shared.database().is_none() {
        if watch.changed().await.is_err() {
            return;
        }
    }
    // What Meta said while this server was away comes in first.
    let mut wait = WAITS;
    loop {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = match shared.database().filter(|_| !shared.is_moving()) {
            Some(db) => give_up(&shared, &db).await.unwrap_or_else(|error| {
                tracing::warn!(reason = %format!("{error:#}"), "lost messages were not looked at");
                WAITS
            }),
            None => WAITS,
        };
    }
}

/// Gives in how many seconds to look again. Nothing that is handed over meanwhile is given up
/// before that.
async fn give_up(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<u64> {
    let lost = db.whatsapp_messages_lost(WAITS as i64, ONE_DAY).await?;
    for chat in &lost.chats {
        news::changed(shared, &[Part::Messages, Part::Chats], Some(chat));
    }
    if lost.of_campaign {
        news::changed(shared, &[Part::Campaigns], None);
        shared.whatsapp.campaigns.wake();
    }
    let next = lost.next.and_then(|next| u64::try_from(next).ok());
    Ok(next.unwrap_or(WAITS).clamp(1, WAITS))
}
