//! What Meta reports: who wrote and what they wrote. Meta may tell it twice, so a row comes
//! in once.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::kept::{add_many, save, select};
use super::{WhatsAppBy, WhatsAppChat, WhatsAppRow, write};
use crate::Database;

impl Database {
    /// Puts in what Meta reports and gives what is new. A row that is there already, by
    /// Meta's id of it, stays as it is.
    pub fn whatsapp_came<T: WhatsAppRow>(
        &self,
        rows: Vec<T>,
    ) -> impl Future<Output = anyhow::Result<Vec<T>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                add_many(conn, &rows, true).await
            })
            .await
        })
    }

    /// The chat of whoever Meta names, by Meta's id of them or their phone number on one
    /// number. A new one is made when there is none, and what wasn't known is filled in.
    pub fn whatsapp_chat_of(
        &self,
        who: WhatsAppChat,
    ) -> impl Future<Output = anyhow::Result<WhatsAppChat>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.chats t \
                      WHERE t.number = $1 AND (t.meta_id = $2 OR t.phone = $3) \
                      ORDER BY t.meta_id = $2 DESC NULLS LAST FOR UPDATE",
                    select("t", WhatsAppChat::COLUMNS)
                );
                // When somebody else makes the same chat at this moment, it is there the
                // second time.
                for _ in 0..2 {
                    let found: Vec<WhatsAppChat> = sqlx::query_as(AssertSqlSafe(sql.clone()))
                        .bind(&who.number)
                        .bind(&who.meta_id)
                        .bind(&who.phone)
                        .fetch_all(&mut *conn)
                        .await
                        .context("look for the chat of somebody")?;
                    let alone = found.len() == 1;
                    if let Some(before) = found.into_iter().next() {
                        let mut chat = before.clone();
                        if alone {
                            chat.meta_id = chat.meta_id.or(who.meta_id.clone());
                            chat.phone = chat.phone.or(who.phone.clone());
                        }
                        if who.username.is_some() {
                            chat.username = who.username.clone();
                        }
                        if chat.person.is_empty() {
                            chat.person = who.person.clone();
                        }
                        save(&mut *conn, std::slice::from_ref(&before.id), &before, &chat).await?;
                        return Ok(chat);
                    }
                    let made = add_many(&mut *conn, std::slice::from_ref(&who), true).await?;
                    if let Some(chat) = made.into_iter().next() {
                        return Ok(chat);
                    }
                }
                anyhow::bail!("a chat could neither be found nor made")
            })
            .await
        })
    }
}
