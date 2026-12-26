//! The hour a workspace's daily copies are made, and whether one is due.

use crate::Database;
use anyhow::Context;

/// The minute after the hour that this workspace's copies are planned for, from 0 to 9.
/// It is worked out from the workspace's id so that not every business sends at once.
pub fn backup_minute(workspace: &str) -> u8 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in workspace.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    (hash % 10) as u8
}

impl Database {
    /// The hour the workspace's copies are made in its time zone, or `None` for automatic.
    pub fn backup_hour(&self) -> impl Future<Output = anyhow::Result<Option<u8>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let hour: Option<i32> =
                sqlx::query_scalar("SELECT hour::int FROM blank_core.backup_hour WHERE id")
                    .fetch_one(db.core())
                    .await
                    .context("read the hour copies are made")?;
            Ok(hour.map(|hour| hour as u8))
        })
    }

    /// Keeps the hour the workspace's copies are made, or `None` for automatic.
    pub fn set_backup_hour(
        &self,
        hour: Option<u8>,
    ) -> impl Future<Output = anyhow::Result<Option<u8>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let stored: Option<i32> = sqlx::query_scalar(
                "UPDATE blank_core.backup_hour SET hour = $1::smallint \
                 WHERE id RETURNING hour::int",
            )
            .bind(hour.map(i16::from))
            .fetch_one(db.core())
            .await
            .context("keep the hour copies are made")?;
            Ok(stored.map(|hour| hour as u8))
        })
    }

    /// Whether a copy is due at `now`, in seconds since 1970, when the newest copy in the
    /// store was made at `last_made_at` (UTC, as the service writes it). A workspace with
    /// no copy at all is due at once.
    pub fn backup_due(
        &self,
        workspace: &str,
        last_made_at: Option<&str>,
        now: i64,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let last_made_at = last_made_at.map(str::to_string);
        let minute = i32::from(backup_minute(workspace));
        self.run(async move {
            let hour = db.backup_hour().await?.unwrap_or(2);
            let time_zone = db.time_zone().to_string();
            let due: bool = sqlx::query_scalar(
                "WITH at AS (SELECT to_timestamp($1::double precision) AS now, $2::text AS tz), \
                      days AS (SELECT (now AT TIME ZONE tz)::date - off AS day \
                                 FROM at, generate_series(0, 3) AS off), \
                      moments AS (SELECT ((day + make_interval(hours => $3::int, mins => $4::int)) \
                                            AT TIME ZONE tz) AS at, now \
                                    FROM days, at) \
                 SELECT CASE \
                     WHEN $5::timestamptz IS NULL THEN true \
                     ELSE COALESCE((SELECT max(at) FROM moments WHERE at <= now) \
                                           > $5::timestamptz, false) \
                 END",
            )
            .bind(now as f64)
            .bind(&time_zone)
            .bind(i32::from(hour))
            .bind(minute)
            .bind(last_made_at)
            .fetch_one(db.core())
            .await
            .context("work out whether a copy is due")?;
            Ok(due)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_id_picks_a_stable_minute() {
        let minute = backup_minute("w_0123456789abcdefghij");
        assert!(minute < 10);
        assert_eq!(minute, backup_minute("w_0123456789abcdefghij"));
    }
}
