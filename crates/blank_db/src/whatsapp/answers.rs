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

/// Every file in some answers.
fn files_in(answers: &mut Value) -> impl Iterator<Item = &mut Map<String, Value>> {
    let answers = answers.as_array_mut().into_iter().flatten();
    let files = answers.filter_map(|answer| answer["answer"]["value"].as_array_mut());
    files.flatten().filter_map(Value::as_object_mut)
}

/// Meta's ids of the files in a message with answers.
pub(super) fn files_at_meta(message: &WhatsAppMessage) -> Vec<String> {
    let mut answers = Value::Array(answers_in(&message.content));
    let ids = files_in(&mut answers).filter_map(|file| file.get("at_meta")?.as_str());
    ids.map(str::to_string).collect()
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

    /// Puts a fetched file into the answers of its message. Gives the message, or nothing when
    /// it was taken back meanwhile.
    pub fn whatsapp_answer_file_came(
        &self,
        place: i64,
        file: Map<String, Value>,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppMessage>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let of: Option<(Option<String>, String)> = sqlx::query_as(
                    "DELETE FROM blank_core.whatsapp_files WHERE place = $1 \
                     RETURNING message, at_meta",
                )
                .bind(place)
                .fetch_optional(&mut *conn)
                .await
                .context("take out a file of an answer that is there")?;
                let Some((Some(message), at_meta)) = of else {
                    return Ok(None);
                };
                let put = |answers: &mut Value| {
                    for known in files_in(answers) {
                        if known.get("at_meta").and_then(Value::as_str) == Some(&at_meta) {
                            known.remove("at_meta");
                            known.extend(file.clone());
                        }
                    }
                };
                let key = [message];
                let Some(before) = get::<WhatsAppMessage>(&mut *conn, &key, true).await? else {
                    return Ok(None);
                };
                let mut now = before.clone();
                if let Some(answers) = now.content.get_mut("answers") {
                    put(answers);
                }
                save(&mut *conn, &key, &before, &now).await?;
                if let Some(before) = of_message(&mut *conn, &now.id, true).await? {
                    let mut kept = before.clone();
                    let mut answers = Value::Array(std::mem::take(&mut kept.answers.0));
                    put(&mut answers);
                    if let Value::Array(answers) = answers {
                        kept.answers.0 = answers;
                    }
                    let key = [kept.place.to_string()];
                    save(&mut *conn, &key, &before, &kept).await?;
                }
                Ok(Some(now))
            })
            .await
        })
    }
}
