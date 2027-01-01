//! The chats in which the AI reads what a customer wrote, because the owner has told Blank
//! what to do with such messages.

use std::future::Future;

use anyhow::Context;

use crate::Database;

/// How many times the AI reads one chat in an hour, at most. What comes after waits.
const MOST_IN_HOUR: i32 = 12;

/// How often a reading that failed is tried again.
const MOST_TRIES: i32 = 2;

/// How a reading of a chat ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatsAppReadingEnd {
    Read,
    /// The AI could not be had. It doesn't count as a try.
    Later,
    Failed,
}

impl Database {
    /// The next chat to read, which is now under way, with the place of the newest message that
    /// an earlier reading was given.
    pub fn next_whatsapp_reading(
        &self,
    ) -> impl Future<Output = anyhow::Result<Option<(String, Option<i64>)>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_as(
                "UPDATE blank_core.whatsapp_readings r \
                    SET status = 'under_way', \
                        in_hour = CASE WHEN h.same THEN r.in_hour + 1 ELSE 1 END, \
                        hour_began = CASE WHEN h.same THEN r.hour_began ELSE now() END \
                   FROM (SELECT chat, hour_began > now() - interval '1 hour' AS same \
                           FROM blank_core.whatsapp_readings \
                          WHERE status = 'waiting' AND wait_until <= now() \
                            AND (in_hour < $1 OR hour_began <= now() - interval '1 hour') \
                          ORDER BY wait_until LIMIT 1 FOR UPDATE SKIP LOCKED) h \
                  WHERE r.chat = h.chat \
                  RETURNING r.chat, r.given",
            )
            .bind(MOST_IN_HOUR)
            .fetch_optional(db.core())
            .await
            .context("take the next chat to read")
        })
    }

    /// Keeps how the reading of a chat ended, and how far it got: `given` is the place of the
    /// newest message it was given. When the customer wrote again meanwhile, the chat still
    /// waits to be read again.
    pub fn whatsapp_reading_over(
        &self,
        chat: &str,
        end: WhatsAppReadingEnd,
        given: Option<i64>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, chat) = (self.clone(), chat.to_string());
        self.run(async move {
            let (read, failed) = (
                end == WhatsAppReadingEnd::Read,
                end == WhatsAppReadingEnd::Failed,
            );
            sqlx::query(
                "UPDATE blank_core.whatsapp_readings SET given = greatest(given, $2) \
                  WHERE chat = $1 AND $3",
            )
            .bind(&chat)
            .bind(given)
            .bind(read)
            .execute(db.core())
            .await
            .context("keep how far the reading of a chat got")?;
            sqlx::query(
                "UPDATE blank_core.whatsapp_readings \
                    SET status = CASE WHEN $2 THEN 'read' \
                                      WHEN $3 AND tries >= $4 THEN 'failed' \
                                      ELSE 'waiting' END, \
                        wait_until = now() + interval '1 minute', \
                        tries = tries + $3::integer, \
                        in_hour = greatest(in_hour - (NOT $2 AND NOT $3)::integer, 0) \
                  WHERE chat = $1 AND status = 'under_way'",
            )
            .bind(&chat)
            .bind(read)
            .bind(failed)
            .bind(MOST_TRIES)
            .execute(db.core())
            .await
            .context("keep how the reading of a chat ended")?;
            Ok(())
        })
    }

    /// Puts the readings that were under way when Blank stopped back to waiting.
    pub fn reset_whatsapp_readings(
        &self,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.whatsapp_readings SET status = 'waiting' \
                  WHERE status = 'under_way'",
            )
            .execute(db.core())
            .await
            .context("put the chats that were being read back")?;
            Ok(())
        })
    }
}
