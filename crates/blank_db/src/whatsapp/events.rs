//! Each event from Meta as it came, kept until Blank has worked it off. Only Blank's own
//! role reaches them.

use anyhow::Context;

use super::{Stored, WhatsAppBy, quickly, write};
use crate::Database;

/// Once the events read at once have this many bytes, the rest waits for the next time.
const MOST_AT_ONCE: i64 = 2 * 1024 * 1024;

/// One event that waits. It has no `Debug`, because of the words and numbers in it.
#[derive(Clone, PartialEq)]
pub struct WhatsAppEvent {
    /// Its place in the order they came in.
    pub place: i64,
    pub body: serde_json::Value,
    /// How many seconds ago it came in.
    pub age: i64,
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

    /// The events whose time has come, in the order they came in: the ones about calls, or the
    /// others. Large ones come a few at a time, so that they fit into memory.
    pub fn whatsapp_events_due(
        &self,
        calls: bool,
        count: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppEvent>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<(i64, Stored<serde_json::Value>, i64)> = sqlx::query_as(
                "SELECT place, body, floor(extract(epoch FROM now() - came_at))::bigint FROM \
                    (SELECT place, body, came_at, \
                            sum(pg_column_size(body)) OVER (ORDER BY place) \
                                - pg_column_size(body) AS before \
                       FROM blank_core.whatsapp_events \
                      WHERE calls = $3 AND next_try_at <= now() ORDER BY place LIMIT $1) due \
                  WHERE before < $2 ORDER BY place",
            )
            .bind(i64::from(count))
            .bind(MOST_AT_ONCE)
            .bind(calls)
            .fetch_all(db.core())
            .await
            .context("read the events from Meta that wait")?;
            Ok(rows
                .into_iter()
                .map(|(place, Stored(body), age)| WhatsAppEvent { place, body, age })
                .collect())
        })
    }

    /// Takes out events that are worked off.
    pub fn whatsapp_events_done(
        &self,
        places: Vec<i64>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                quickly(conn).await?;
                sqlx::query("DELETE FROM blank_core.whatsapp_events WHERE place = ANY ($1)")
                    .bind(&places)
                    .execute(conn)
                    .await
                    .context("take out events from Meta")?;
                Ok(())
            })
            .await
        })
    }

    /// In how many seconds the next event about calls, or the next other one, is due, and
    /// nothing when none waits.
    pub fn whatsapp_events_next(
        &self,
        calls: bool,
    ) -> impl Future<Output = anyhow::Result<Option<u32>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let seconds: Option<i64> = sqlx::query_scalar(
                "SELECT ceil(extract(epoch FROM min(next_try_at) - now()))::bigint \
                   FROM blank_core.whatsapp_events WHERE calls = $1",
            )
            .bind(calls)
            .fetch_one(db.core())
            .await
            .context("ask when the next event from Meta is due")?;
            Ok(seconds.map(|seconds| seconds.clamp(0, i64::from(u32::MAX)) as u32))
        })
    }

    /// Keeps what couldn't be worked off of an event, with why, and tries it again after some
    /// seconds. Why must hold no name, no number and no words of a message.
    pub fn whatsapp_event_failed(
        &self,
        place: i64,
        left: serde_json::Value,
        why: &str,
        seconds: u32,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, why) = (self.clone(), why.to_string());
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.whatsapp_events \
                    SET body = $4, tries = tries + 1, error = $2, \
                        next_try_at = now() + make_interval(secs => $3) \
                  WHERE place = $1",
            )
            .bind(place)
            .bind(&why)
            .bind(f64::from(seconds))
            .bind(Stored(left))
            .execute(db.core())
            .await
            .context("put off an event from Meta")?;
            Ok(())
        })
    }
}
