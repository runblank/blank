//! Actions with a time: rows of Today that wait for it once a person approved them, and then
//! run by themselves. Every change of where one stands is a single step that says what it must
//! find, so that nothing runs twice when two things happen at once.

use anyhow::Context;

use crate::Database;

/// Why an action ended that the person stopped.
pub(crate) const STOPPED: &str = "You stopped it.";

/// Says that a running action should stop. It holds `true` once somebody asked.
pub type Stop = tokio::sync::watch::Receiver<bool>;

/// Waits until somebody asks to stop, which may be never.
pub(crate) async fn asked_to_stop(stop: Option<Stop>) {
    if let Some(mut stop) = stop
        && stop.wait_for(|asked| *asked).await.is_ok()
    {
        return;
    }
    std::future::pending().await
}

/// When an action should run, and the request it was prepared in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionTime {
    /// In seconds since 1970.
    pub at: i64,
    /// The turn's id.
    pub turn: Option<i64>,
}

/// What a row that runs says to whoever wants to change it.
pub(crate) fn runs_now(id: i64) -> String {
    format!("Row {id} is running now.")
}

/// What the rows that these changes touch hold now, as JSON text. An empty list for a row
/// without a time, which is checked as its changes say themselves.
pub(crate) async fn stands(
    db: &Database,
    time: Option<ActionTime>,
    changes: &str,
) -> anyhow::Result<String> {
    if time.is_none() {
        return Ok("[]".to_string());
    }
    sqlx::query_scalar("SELECT blank.rows_stand($1::jsonb)::text")
        .bind(changes)
        .fetch_one(db.org())
        .await
        .context("read what an action's rows hold")
}
