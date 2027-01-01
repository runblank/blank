//! Ends calls whose end Meta never told, so that nothing rings for good.

use std::{sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy, WhatsAppCall};

use super::{RINGING, RINGS_AT_MOST, moment, over, told};
use crate::shared::Shared;

/// How long somebody can be on a call, in seconds, before it surely is over.
const TALKS_AT_MOST: i64 = 24 * 60 * 60;

/// The longest rest when no call is open.
const REST: Duration = Duration::from_secs(60 * 60);

/// How long until the calls are looked at again after the database had trouble.
const AFTER_TROUBLE: Duration = Duration::from_secs(5);

/// Looks after the open calls for as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    loop {
        let began = shared.whatsapp.calls.began.notified();
        let rest = match shared.database().filter(|_| !shared.is_moving()) {
            Some(db) => match forgotten(&shared, &db).await {
                Ok(rest) => rest,
                Err(error) => {
                    tracing::warn!(reason = %error.root_cause(), "the open calls wait");
                    AFTER_TROUBLE
                }
            },
            None => AFTER_TROUBLE,
        };
        tokio::select! {
            () = began => {}
            () = tokio::time::sleep(rest) => {}
            opened = watch.changed() => if opened.is_err() { return },
        }
    }
}

/// Ends the calls that can't go on any more, and gives how long until the next one may be one.
async fn forgotten(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<Duration> {
    let (by, now) = (WhatsAppBy::Blank, moment());
    let mut rest = REST;
    for call in db.whatsapp_calls_open(by).await? {
        let left = goes_on_until(&call) - now;
        if let Ok(left @ 1..) = u64::try_from(left) {
            rest = rest.min(Duration::from_secs(left));
            continue;
        }
        let changed = db.change_whatsapp_row::<WhatsAppCall>(by, &[&call.id], move |row| {
            if goes_on_until(row) <= now {
                over(row, now);
            }
        });
        if let Some(row) = changed.await? {
            shared.whatsapp.calls.sounds().remove(&row.id);
            told(shared, &row);
        }
    }
    Ok(rest)
}

fn goes_on_until(call: &WhatsAppCall) -> i64 {
    match call.state == RINGING {
        true => call.started_at + RINGS_AT_MOST,
        false => call.answered_at.unwrap_or(call.started_at) + TALKS_AT_MOST,
    }
}
