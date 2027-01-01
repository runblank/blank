//! Messages that come in, and what happens to one later.

use anyhow::Context;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::people::{self, Named};
use super::{WhatsAppReport, WhatsAppTaken, chat, news};
use crate::whatsapp::answers::files_at_meta;
use crate::whatsapp::kept::{add_many, by_meta_id, get, save};
use crate::whatsapp::{Stored, WhatsAppChat, WhatsAppMessage};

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
    let who = &report.who;
    let chat = match [&who.meta_id, &who.phone, &who.username] {
        // Meta doesn't say whose chat it is in, but the message stands there already.
        [None, None, None] => chat_with(&mut *conn, message).await?,
        _ => chat(&mut *conn, report).await?,
    };
    let Some(chat) = chat else {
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
    if message.from_customer {
        news::code(&mut *conn, &chat, report).await?;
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
    for file in file
        .map(str::to_string)
        .into_iter()
        .chain(files_at_meta(&kept))
    {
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

/// The chat in which a message with the same id stands.
async fn chat_with(
    conn: &mut PgConnection,
    message: &WhatsAppMessage,
) -> anyhow::Result<Option<WhatsAppChat>> {
    let meta_id = message.meta_id.as_deref().unwrap_or_default();
    match by_meta_id::<WhatsAppMessage>(&mut *conn, meta_id, true).await? {
        Some(known) => get(conn, &[known.chat], true).await,
        None => Ok(None),
    }
}

/// Changes a message by Meta's id of it.
pub(super) async fn change(
    conn: &mut PgConnection,
    meta_id: &str,
    change: impl FnOnce(&mut WhatsAppMessage),
) -> anyhow::Result<WhatsAppTaken> {
    let Some(before) = by_meta_id::<WhatsAppMessage>(&mut *conn, meta_id, true).await? else {
        return Ok(WhatsAppTaken::Unknown);
    };
    let mut message = before.clone();
    change(&mut message);
    save(
        &mut *conn,
        std::slice::from_ref(&before.id),
        &before,
        &message,
    )
    .await?;
    Ok(WhatsAppTaken::changed(&before.chat, message != before))
}

/// Puts in a reaction that is from the customer or not, and in a group from this member.
/// Everybody has one for a message. One that was taken back leaves its moment behind, so that
/// an older one doesn't come back.
pub(super) fn react(
    reactions: &mut Vec<Value>,
    (from_customer, by): (bool, Option<&Named>),
    emoji: Option<&str>,
    at: i64,
) {
    let mut reaction = json!({ "from_customer": from_customer, "at": at });
    if let Some(Named { who, name }) = by {
        reaction["who"] = who.as_str().into();
        reaction["by"] = name.as_str().into();
    }
    if let Some(emoji) = emoji {
        reaction["emoji"] = emoji.into();
    }
    let same = |known: &Value| {
        known["from_customer"] == from_customer && (by.is_none() || known["who"] == reaction["who"])
    };
    let newer = |known: &Value| known["at"].as_i64().is_some_and(|known| known > at);
    let stands = |known: &Value| *known == reaction || same(known) && newer(known);
    if !reactions.iter().any(stands) {
        reactions.retain(|known| !same(known));
        reactions.push(reaction);
    }
}

/// Gives a message other words, unless it has newer ones or was taken back.
pub(super) fn edit(message: &mut WhatsAppMessage, text: &str, at: i64) {
    if message.deleted_at.is_some() || message.edited_at.is_some_and(|known| known > at) {
        return;
    }
    message.edited_at = Some(at);
    message.text = text.to_string();
    let words = message.content.0.entry("text").or_insert(Value::Null);
    *words = text.into();
}

/// Takes a message back. Nothing that it held is kept.
pub(super) async fn take_back(
    conn: &mut PgConnection,
    meta_id: &str,
    at: i64,
) -> anyhow::Result<WhatsAppTaken> {
    let Some(before) = by_meta_id::<WhatsAppMessage>(&mut *conn, meta_id, true).await? else {
        return Ok(WhatsAppTaken::Unknown);
    };
    if before.deleted_at.is_some() {
        return Ok(WhatsAppTaken::Same);
    }
    let mut message = before.clone();
    message.deleted_at = Some(at);
    message.text = String::new();
    message.file = None;
    message.transcript = None;
    message.content = Stored(
        [("kind".to_string(), json!("deleted"))]
            .into_iter()
            .collect(),
    );
    save(
        &mut *conn,
        std::slice::from_ref(&before.id),
        &before,
        &message,
    )
    .await?;
    sqlx::query("DELETE FROM blank_core.whatsapp_files WHERE message = $1")
        .bind(&before.id)
        .execute(&mut *conn)
        .await
        .context("don't fetch a file that was taken back")?;
    Ok(WhatsAppTaken::TakenBack(before.chat, before.file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_reaction_stands() {
        let mut reactions = Vec::new();
        let customer = (true, None);
        react(&mut reactions, customer, Some("👍"), 10);
        react(&mut reactions, (false, None), Some("🙏"), 11);
        react(&mut reactions, customer, None, 30);
        // Both come late.
        react(&mut reactions, customer, Some("❤️"), 20);
        react(&mut reactions, customer, Some("👍"), 10);
        let shown: Vec<&str> = reactions
            .iter()
            .filter_map(|r| r["emoji"].as_str())
            .collect();
        assert_eq!(shown, ["🙏"]);
        react(&mut reactions, customer, Some("❤️"), 31);
        assert_eq!(reactions.len(), 2);
    }

    #[test]
    fn the_newest_words_stand() {
        let mut message = WhatsAppMessage::default();
        edit(&mut message, "second", 20);
        edit(&mut message, "first", 10);
        assert_eq!(message.text, "second");
        assert_eq!(message.content.0["text"], "second");
        message.deleted_at = Some(30);
        edit(&mut message, "third", 25);
        assert_eq!(message.text, "second");
    }
}
