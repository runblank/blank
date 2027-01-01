//! What happens to a chat that nobody wrote: a changed security code or phone number, stopped
//! offers, free messages. Each leaves a line in the chat, once.

use anyhow::Context;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::{WhatsAppReport, WhatsAppTaken, change, chat, find, join};
use crate::whatsapp::kept::{add_many, get};
use crate::whatsapp::{Stored, WhatsAppChat, WhatsAppMessage};

/// Writes a line into a chat, unless it stands there already.
pub(super) async fn line(
    conn: &mut PgConnection,
    chat: &WhatsAppChat,
    at: i64,
    meta_id: Option<&str>,
    (what, more): (&str, Value),
) -> anyhow::Result<bool> {
    let mut content = json!({ "kind": "system", "what": what });
    if let (Some(content), Value::Object(more)) = (content.as_object_mut(), more) {
        content.extend(more);
    }
    let there: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM whatsapp.messages \
                         WHERE chat = $1 AND kind = 'system' AND content = $2 \
                           AND (at = to_timestamp($3) OR $4))",
    )
    .bind(&chat.id)
    .bind(&content)
    .bind(at)
    .bind(what == "free_until")
    .fetch_one(&mut *conn)
    .await
    .context("look for a line in a chat")?;
    if there {
        return Ok(false);
    }
    let row = WhatsAppMessage {
        chat: chat.id.clone(),
        number: chat.number.clone(),
        from_customer: true,
        kind: "system".to_string(),
        at,
        meta_id: meta_id.map(str::to_string),
        content: Stored(content.as_object().cloned().unwrap_or_default()),
        ..WhatsAppMessage::default()
    };
    let added = add_many(conn, &[row], true).await?;
    Ok(!added.is_empty())
}

/// Takes in what stands for the customer's security code when they wrote something. A new
/// one means that somebody else may have their number now.
pub(super) async fn code(
    conn: &mut PgConnection,
    chat: &WhatsAppChat,
    report: &WhatsAppReport,
) -> anyhow::Result<()> {
    let late = chat.customer_wrote_at > Some(report.at);
    if report.who.code.is_none() || report.who.code == chat.code || late {
        return Ok(());
    }
    let now = WhatsAppChat {
        code: report.who.code.clone(),
        ..chat.clone()
    };
    change(&mut *conn, chat, &now).await?;
    if chat.code.is_some() {
        code_changed(conn, &now, report.at).await?;
    }
    Ok(())
}

async fn code_changed(
    conn: &mut PgConnection,
    chat: &WhatsAppChat,
    at: i64,
) -> anyhow::Result<bool> {
    let new = line(&mut *conn, chat, at, None, ("code_changed", Value::Null)).await?;
    if new {
        let now = WhatsAppChat {
            code_changed_at: chat.code_changed_at.max(Some(at)),
            ..chat.clone()
        };
        change(conn, chat, &now).await?;
    }
    Ok(new)
}

/// Meta says that the customer's security code changed, without what stands for the new one.
pub(super) async fn another_code(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
) -> anyhow::Result<WhatsAppTaken> {
    let Some(chat) = chat(&mut *conn, report).await? else {
        return Ok(WhatsAppTaken::Unknown);
    };
    let new = code_changed(conn, &chat, report.at).await?;
    Ok(WhatsAppTaken::changed(&chat.id, new))
}

/// The customer stopped offers, or takes them again. How it stands is what they said last.
pub(super) async fn offers(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
    stopped: bool,
) -> anyhow::Result<WhatsAppTaken> {
    let Some(chat) = chat(&mut *conn, report).await? else {
        return Ok(WhatsAppTaken::Unknown);
    };
    let mut said: Vec<(i64, bool)> = sqlx::query_as(
        "SELECT floor(extract(epoch FROM at))::bigint, content->>'what' = 'offers_stopped' \
           FROM whatsapp.messages \
          WHERE chat = $1 AND kind = 'system' \
            AND content->>'what' IN ('offers_stopped', 'offers_resumed') \
          ORDER BY at, place",
    )
    .bind(&chat.id)
    .fetch_all(&mut *conn)
    .await
    .context("read what somebody said about offers")?;
    if !is_news(&said, report.at, stopped) {
        return Ok(WhatsAppTaken::Same);
    }
    let what = match stopped {
        true => "offers_stopped",
        false => "offers_resumed",
    };
    line(&mut *conn, &chat, report.at, None, (what, Value::Null)).await?;
    said.push((report.at, stopped));
    let last = said.iter().max_by_key(|(at, _)| *at);
    let now = WhatsAppChat {
        offers_stopped_at: last.and_then(|(at, stopped)| stopped.then_some(*at)),
        ..chat.clone()
    };
    change(conn, &chat, &now).await?;
    Ok(WhatsAppTaken::Changed(chat.id))
}

/// Whether this differs from what they had said about offers until then. Everybody takes
/// them at first.
fn is_news(said: &[(i64, bool)], at: i64, stopped: bool) -> bool {
    let until_then = said.iter().filter(|(then, _)| *then <= at);
    until_then
        .max_by_key(|(then, _)| *then)
        .is_some_and(|(_, stopped)| *stopped)
        != stopped
}

/// Everything to them is free until this moment.
pub(super) async fn free(
    conn: &mut PgConnection,
    chat: &str,
    at: i64,
    until: i64,
) -> anyhow::Result<bool> {
    let id = [chat.to_string()];
    let Some(chat) = get::<WhatsAppChat>(&mut *conn, &id, true).await? else {
        return Ok(false);
    };
    if chat.free_until >= Some(until) {
        return Ok(false);
    }
    line(
        &mut *conn,
        &chat,
        at,
        None,
        ("free_until", json!({ "at": until })),
    )
    .await?;
    let now = WhatsAppChat {
        free_until: Some(until),
        ..chat.clone()
    };
    change(conn, &chat, &now).await?;
    Ok(true)
}

/// Somebody has another phone number or another id at Meta from now on. When they wrote with
/// it already, both chats become one.
pub(super) async fn moved(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
    message: &str,
    phone: Option<&str>,
    meta_id: Option<&str>,
) -> anyhow::Result<WhatsAppTaken> {
    let now = WhatsAppChat {
        phone: phone.map(str::to_string),
        meta_id: meta_id.map(str::to_string),
        ..WhatsAppChat::default()
    };
    let Some(before) = find(&mut *conn, &report.who).await?.into_iter().next() else {
        return Ok(WhatsAppTaken::Same);
    };
    let others = WhatsAppChat {
        number: before.number.clone(),
        ..now.clone()
    };
    for other in find(&mut *conn, &others).await? {
        if other.id != before.id {
            join(&mut *conn, &before.id, &other.id).await?;
        }
    }
    let Some(before) = get::<WhatsAppChat>(&mut *conn, &[before.id], true).await? else {
        return Ok(WhatsAppTaken::Same);
    };
    let chat = WhatsAppChat {
        phone: now.phone.or(before.phone.clone()),
        meta_id: now.meta_id.or(before.meta_id.clone()),
        ..before.clone()
    };
    change(&mut *conn, &before, &chat).await?;
    if let Some(phone) = phone.filter(|_| chat.phone != before.phone) {
        let news = ("number_changed", json!({ "phone": phone }));
        line(conn, &chat, report.at, Some(message), news).await?;
    }
    Ok(WhatsAppTaken::changed(&before.id, chat != before))
}

#[cfg(test)]
mod tests {
    use super::is_news;

    #[test]
    fn offers_stand_as_they_said_last() {
        assert!(!is_news(&[], 10, false));
        assert!(is_news(&[], 10, true));
        let said = [(10, true), (30, false)];
        assert!(!is_news(&said, 10, true));
        // Comes late, and says what they had said already.
        assert!(!is_news(&said, 20, true));
        assert!(is_news(&said, 20, false));
        assert!(is_news(&said, 40, true));
    }
}
