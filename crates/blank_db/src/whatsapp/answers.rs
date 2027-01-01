//! What people fill in in a flow, from the message it came with.

use anyhow::Context;
use serde_json::{Map, Value};
use sqlx::PgConnection;

use super::kept::{get, save};
use super::{Stored, WhatsAppBy, WhatsAppFlow, WhatsAppFlowAnswer, WhatsAppMessage, write};
use crate::Database;

/// The answers of a message, and nothing for any other message.
fn answers_in(content: &Map<String, Value>) -> Vec<Value> {
    let answers = content.get("answers").and_then(Value::as_array);
    answers.cloned().unwrap_or_default()
}

pub(super) async fn of_message(
    conn: &mut PgConnection,
    message: &str,
    lock: bool,
) -> anyhow::Result<Option<WhatsAppFlowAnswer>> {
    let place: Option<i64> =
        sqlx::query_scalar("SELECT place FROM whatsapp.flow_answers WHERE message = $1")
            .bind(message)
            .fetch_optional(&mut *conn)
            .await
            .context("look for the answers of a message")?;
    match place {
        Some(place) => get(conn, &[place.to_string()], lock).await,
        None => Ok(None),
    }
}

impl Database {
    /// Counts the answers of a message to this flow, once. `read` puts them into the words of
    /// the flow. Gives the answers as they are kept.
    pub fn whatsapp_flow_answered(
        &self,
        message: &str,
        flow: &str,
        read: impl FnOnce(&mut Map<String, Value>) + Send + 'static,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppFlowAnswer>>> + Send + 'static {
        let (db, message, flow) = (self.clone(), message.to_string(), flow.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let key = [message];
                let Some(before) = get::<WhatsAppMessage>(&mut *conn, &key, true).await? else {
                    return Ok(None);
                };
                if let Some(known) = of_message(&mut *conn, &before.id, true).await? {
                    return Ok(Some(known));
                }
                let mut now = before.clone();
                read(&mut now.content.0);
                save(&mut *conn, &key, &before, &now).await?;
                sqlx::query(
                    "INSERT INTO whatsapp.flow_answers (flow, chat, at, answers, number, message) \
                     VALUES ($1, $2, to_timestamp($3), $4, $5, $6)",
                )
                .bind(&flow)
                .bind(&now.chat)
                .bind(now.at as f64)
                .bind(Stored(answers_in(&now.content)))
                .bind(&now.number)
                .bind(&now.id)
                .execute(&mut *conn)
                .await
                .context("keep what somebody filled in")?;
                let key = [flow];
                if let Some(before) = get::<WhatsAppFlow>(&mut *conn, &key, true).await? {
                    let mut now = before.clone();
                    now.answered += 1;
                    save(&mut *conn, &key, &before, &now).await?;
                }
                of_message(&mut *conn, &now.id, true).await
            })
            .await
        })
    }
}
