//! Handing a campaign's message to Meta at most once. A message that somebody wrote can be sent
//! again by whoever sees that it didn't go out. Nobody sees that of one among ten thousand.

use anyhow::Context;

use super::{WhatsAppBy, write};
use crate::Database;

impl Database {
    /// Notes that a message of a campaign is being handed to Meta. Gives whether it may be: not
    /// once it was taken back.
    pub fn hand_whatsapp_message(
        &self,
        id: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, id) = (self.clone(), id.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let noted = sqlx::query(
                    "UPDATE whatsapp.messages SET handed_at = now() \
                      WHERE id = $1 AND state = 'sending'",
                )
                .bind(&id)
                .execute(conn)
                .await
                .context("note that a message is handed to Meta")?;
                Ok(noted.rows_affected() > 0)
            })
            .await
        })
    }

    /// Meta surely hasn't got the message. Gives whether it is still to be sent.
    pub fn whatsapp_message_not_handed(
        &self,
        id: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, id) = (self.clone(), id.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let noted = sqlx::query(
                    "UPDATE whatsapp.messages SET handed_at = NULL \
                      WHERE id = $1 AND state = 'sending'",
                )
                .bind(&id)
                .execute(conn)
                .await
                .context("note that Meta hasn't got a message")?;
                Ok(noted.rows_affected() > 0)
            })
            .await
        })
    }

    /// Gives up on messages that were handed to Meta this many seconds ago without a word from
    /// it since.
    pub fn whatsapp_messages_lost(
        &self,
        seconds: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "UPDATE whatsapp.messages SET state = 'failed', failed_at = now() \
                      WHERE campaign IS NOT NULL AND state = 'sending' \
                        AND handed_at < now() - $1 * interval '1 second'",
                )
                .bind(seconds)
                .execute(conn)
                .await
                .context("give up on messages that Meta said nothing about")?;
                Ok(())
            })
            .await
        })
    }
}
