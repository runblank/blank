//! Asking once a minute whether a copy is due, and trying again after a failure.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use blank_db::Database;

use crate::backup::{Backups, NewestState};
use crate::store::StoreError;

/// How long to wait before trying again after a copy failed, in minutes.
const RETRIES: [u64; 4] = [5, 15, 30, 60];

/// How long to wait before asking the service again when it has not answered yet.
const ASK_AGAIN: Duration = Duration::from_secs(2);

/// Runs the schedule for one machine until it is told to stop.
pub(crate) async fn work(backups: Arc<Backups>) {
    let stop = backups.inner.stop.clone();
    let Some(store) = backups.inner.store.as_ref() else {
        return;
    };
    loop {
        if stop.is_stopped() {
            return;
        }
        match store.list(&stop).await {
            Ok(copies) => {
                backups.set_newest(NewestState::Known(copies.into_iter().next()));
                break;
            }
            Err(StoreError::Stopped) => return,
            Err(_) => {
                tokio::select! {
                    _ = stop.wait() => return,
                    () = tokio::time::sleep(ASK_AGAIN) => {}
                }
            }
        }
    }

    let mut failures = 0usize;
    let mut next_retry: Option<Instant> = None;
    let mut next_check = Instant::now();
    loop {
        if stop.is_stopped() {
            return;
        }
        let Some(db) = backups.inner.shared.database() else {
            tokio::select! {
                _ = stop.wait() => return,
                () = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
            next_check = Instant::now();
            continue;
        };
        let now = Instant::now();
        if now >= next_check {
            let allowed = next_retry.is_none_or(|at| now >= at);
            if allowed
                && is_due(&backups, &db).await == Some(true)
                && let Some(answer) = backups.enqueue_scheduled()
            {
                let result = tokio::select! {
                    _ = stop.wait() => return,
                    result = answer => result,
                };
                match result {
                    Ok(Ok(_)) => {
                        failures = 0;
                        next_retry = None;
                    }
                    _ => {
                        let minutes = RETRIES[failures.min(RETRIES.len() - 1)];
                        failures += 1;
                        next_retry = Some(Instant::now() + Duration::from_secs(minutes * 60));
                    }
                }
            }
            next_check = Instant::now() + Duration::from_secs(60);
            if let Some(at) = next_retry
                && at < next_check
            {
                next_check = at;
            }
        }
        let wait = next_check.saturating_duration_since(Instant::now());
        tokio::select! {
            _ = stop.wait() => return,
            () = backups.inner.schedule_wake.notified() => {
                next_check = Instant::now();
            }
            () = tokio::time::sleep(wait) => {
                next_check = Instant::now();
            }
        }
    }
}

/// Whether a copy is due now. `None` while the newest copy is not known yet.
async fn is_due(backups: &Backups, db: &Database) -> Option<bool> {
    let last = match backups.newest_state() {
        NewestState::Known(Some(copy)) => Some(copy.made_at),
        NewestState::Known(None) => None,
        NewestState::Unknown => return None,
    };
    let now = crate::shared::unix_secs() as i64;
    db.backup_due(&backups.inner.workspace, last.as_deref(), now)
        .await
        .ok()
}
