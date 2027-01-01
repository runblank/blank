//! Handing a message to Meta at most once. When its answer gets lost, Meta may have the message
//! all the same, and only its news say so. Until they come, it is still on its way.

use std::collections::BTreeSet;

use anyhow::Context;

use super::{WhatsAppBy, write};
use crate::Database;

/// The messages that were given up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppLost {
    /// The chats they stand in.
    pub chats: BTreeSet<String>,
    /// Some were of a campaign.
    pub of_campaign: bool,
    /// In how many seconds the next one is given up, when another one is on its way.
    pub next: Option<i64>,
}

impl Database {
    /// Notes that a message is being handed to Meta. Gives whether it may be: not once it was
    /// taken back.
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
    /// it since: on those of a chat, and on those of a campaign.
    pub fn whatsapp_messages_lost(
        &self,
        of_chat: i64,
        of_campaign: i64,
    ) -> impl Future<Output = anyhow::Result<WhatsAppLost>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let gone: Vec<(String, bool)> = sqlx::query_as(
                    "UPDATE whatsapp.messages \
                        SET state = 'failed', failed_at = now(), why = NULL \
                      WHERE state = 'sending' AND handed_at <= now() - interval '1 second' \
                            * CASE WHEN campaign IS NULL THEN $1 ELSE $2 END \
                     RETURNING chat, campaign IS NOT NULL",
                )
                .bind(of_chat)
                .bind(of_campaign)
                .fetch_all(&mut *conn)
                .await
                .context("give up on messages that Meta said nothing about")?;
                let next = sqlx::query_scalar(
                    "SELECT ceil(extract(epoch FROM min(handed_at + interval '1 second' \
                            * CASE WHEN campaign IS NULL THEN $1 ELSE $2 END) - now()))::bigint \
                       FROM whatsapp.messages WHERE state = 'sending' AND handed_at IS NOT NULL",
                )
                .bind(of_chat)
                .bind(of_campaign)
                .fetch_one(conn)
                .await
                .context("look which message is given up next")?;
                Ok(WhatsAppLost {
                    of_campaign: gone.iter().any(|(_, of_campaign)| *of_campaign),
                    chats: gone.into_iter().map(|(chat, _)| chat).collect(),
                    next,
                })
            })
            .await
        })
    }
}
