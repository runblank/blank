//! Messages that come in.

use anyhow::Context;
use sqlx::PgConnection;

use super::people;
use super::{WhatsAppReport, WhatsAppTaken, chat};
use crate::whatsapp::WhatsAppMessage;
use crate::whatsapp::kept::{add_many, by_meta_id, save};

/// A message whose words or file Meta doesn't pass on, or not yet.
const NOT_SUPPORTED: &str = "unsupported";

/// Takes in a message once. One that came as not supported, or without its file, is the real
/// one when that comes later with the same id.
pub(super) async fn came(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
    message: &WhatsAppMessage,
    file: Option<&str>,
) -> anyhow::Result<WhatsAppTaken> {
    let Some(chat) = chat(&mut *conn, report).await? else {
        return Ok(WhatsAppTaken::Unknown);
    };
    let mut row = WhatsAppMessage {
        chat: chat.id.clone(),
        number: chat.number.clone(),
        at: report.at,
        ..message.clone()
    };
    if let Some(member) = people::member(&mut *conn, report).await? {
        row.sent_by = Some(member.name);
    }
    if let Some(answers) = &message.answers {
        let known = by_meta_id::<WhatsAppMessage>(&mut *conn, answers, false).await?;
        row.answers = known.map(|known| known.id).or(row.answers);
    }
    let added = add_many(&mut *conn, std::slice::from_ref(&row), true).await?;
    let kept = match added.into_iter().next() {
        Some(kept) => kept,
        None => {
            let meta_id = row.meta_id.as_deref().unwrap_or_default();
            let Some(before) = by_meta_id::<WhatsAppMessage>(&mut *conn, meta_id, true).await?
            else {
                return Ok(WhatsAppTaken::Same);
            };
            if before.kind != NOT_SUPPORTED || row.kind == NOT_SUPPORTED {
                return Ok(WhatsAppTaken::Again(before.into()));
            }
            let now = WhatsAppMessage {
                kind: row.kind,
                text: row.text,
                content: row.content,
                ..before.clone()
            };
            save(&mut *conn, std::slice::from_ref(&before.id), &before, &now).await?;
            now
        }
    };
    if let Some(file) = file {
        sqlx::query(
            "INSERT INTO blank_core.whatsapp_files (message, at_meta) VALUES ($1, $2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(&kept.id)
        .bind(file)
        .execute(&mut *conn)
        .await
        .context("keep that a file has to be fetched")?;
    }
    // What answered this message before it came named it by Meta's id.
    sqlx::query(
        "UPDATE whatsapp.messages SET answers = $1 \
          WHERE answers = $2 AND answers NOT LIKE 'm\\_%'",
    )
    .bind(&kept.id)
    .bind(&kept.meta_id)
    .execute(&mut *conn)
    .await
    .context("find the replies to a message")?;
    Ok(WhatsAppTaken::Came(kept.into()))
}
