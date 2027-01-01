//! Each event from Meta as it came, kept until Blank has worked it off. Only Blank's own
//! role reaches them.

use anyhow::Context;

use super::Stored;
use crate::Database;

/// One event that waits. It has no `Debug`, because of the words and numbers in it.
#[derive(Clone, PartialEq)]
pub struct WhatsAppEvent {
    /// Its place in the order they came in.
    pub place: i64,
    pub body: serde_json::Value,
    /// How often it was tried without success.
    pub tries: i32,
}

impl Database {
    /// Keeps an event before Meta is told that it came, and gives its place.
    pub fn whatsapp_event_came(
        &self,
        body: serde_json::Value,
    ) -> impl Future<Output = anyhow::Result<i64>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar(
                "INSERT INTO blank_core.whatsapp_events (body) VALUES ($1) RETURNING place",
            )
            .bind(Stored(body))
            .fetch_one(db.core())
            .await
            .context("keep an event from Meta")
        })
    }

    /// The events whose time has come, in the order they came in.
    pub fn whatsapp_events_due(
        &self,
        count: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppEvent>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<(i64, Stored<serde_json::Value>, i32)> = sqlx::query_as(
                "SELECT place, body, tries FROM blank_core.whatsapp_events \
                  WHERE next_try_at <= now() ORDER BY place LIMIT $1",
            )
            .bind(i64::from(count))
            .fetch_all(db.core())
            .await
            .context("read the events from Meta that wait")?;
            Ok(rows
                .into_iter()
                .map(|(place, Stored(body), tries)| WhatsAppEvent { place, body, tries })
                .collect())
        })
    }

    /// Takes out an event that is worked off.
    pub fn whatsapp_event_done(
        &self,
        place: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query("DELETE FROM blank_core.whatsapp_events WHERE place = $1")
                .bind(place)
                .execute(db.core())
                .await
                .context("take out an event from Meta")?;
            Ok(())
        })
    }

    /// Keeps an event that couldn't be worked off, with why, and tries it again after some
    /// seconds. Why must hold no name, no number and no words of a message.
    pub fn whatsapp_event_failed(
        &self,
        place: i64,
        why: &str,
        seconds: u32,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, why) = (self.clone(), why.to_string());
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.whatsapp_events \
                    SET tries = tries + 1, error = $2, \
                        next_try_at = now() + make_interval(secs => $3) \
                  WHERE place = $1",
            )
            .bind(place)
            .bind(&why)
            .bind(f64::from(seconds))
            .execute(db.core())
            .await
            .context("put off an event from Meta")?;
            Ok(())
        })
    }
}
