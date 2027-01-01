//! What customers answer when the business asks whether it may call them.

use anyhow::Context;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::{WhatsAppReport, WhatsAppTaken, change, chat, news};
use crate::whatsapp::WhatsAppChat;

/// After so many calls in a row that they didn't answer, Meta takes the permission back.
const MISSED_IN_A_ROW: u32 = 4;

/// How far this computer's clock may be from Meta's, in seconds.
const CLOCKS_DIFFER: i64 = 60;

/// How long everything can be written to somebody who tapped something, in seconds.
const OPEN_FOR: i64 = 24 * 60 * 60;

/// Takes in until when they may be called. What they said last counts.
pub(super) async fn said(
    conn: &mut PgConnection,
    report: &WhatsAppReport,
    until: Option<i64>,
    by_itself: bool,
) -> anyhow::Result<WhatsAppTaken> {
    let Some(before) = chat(&mut *conn, report).await? else {
        return Ok(WhatsAppTaken::Unknown);
    };
    let at = report.at;
    if before.call_answer_at.is_some_and(|known| known > at) {
        return Ok(WhatsAppTaken::Same);
    }
    let asked = before.asked_to_call_at;
    let asked = asked.filter(|asked| !by_itself && *asked <= at + CLOCKS_DIFFER);
    let mut now = WhatsAppChat {
        may_call_until: until,
        call_answer_at: asked.max(Some(at)),
        ..before.clone()
    };
    let mut changed = false;
    if by_itself {
        if until.is_none() {
            let missed = ("calls_missed", json!({ "calls": MISSED_IN_A_ROW }));
            changed = news::line(&mut *conn, &before, at, None, missed).await?;
        }
    } else {
        now.customer_wrote_at = before.customer_wrote_at.max(Some(at));
        now.can_write_until = before.can_write_until.max(Some(at + OPEN_FOR));
        changed = answered(&mut *conn, &before.id, at, until).await?;
    }
    if until.is_some() {
        now.unanswered_calls = 0;
    }
    change(conn, &before, &now).await?;
    Ok(WhatsAppTaken::changed(&before.id, changed || now != before))
}

/// Puts the answer into the question, and into older ones that were never answered.
async fn answered(
    conn: &mut PgConnection,
    chat: &str,
    at: i64,
    until: Option<i64>,
) -> anyhow::Result<bool> {
    let answer: Value = match until {
        Some(i64::MAX) => json!({ "state": "always" }),
        Some(until) => json!({ "state": "until", "at": until }),
        None => json!({ "state": "no" }),
    };
    let changed = sqlx::query(
        "WITH asked AS ( \
             SELECT id, content, row_number() OVER (ORDER BY at DESC, place DESC) AS back \
               FROM whatsapp.messages \
              WHERE chat = $1 AND kind = 'call_permission' AND NOT from_customer \
                AND state IS DISTINCT FROM 'failed' AND at <= to_timestamp($2)) \
         UPDATE whatsapp.messages m \
            SET content = jsonb_set(m.content, '{answer}', $3) \
           FROM asked a \
          WHERE m.id = a.id AND a.content->'answer' <> $3 \
            AND (a.back = 1 OR a.content #>> '{answer,state}' = 'waiting')",
    )
    .bind(chat)
    .bind(at + CLOCKS_DIFFER)
    .bind(answer)
    .execute(conn)
    .await
    .context("put an answer about calls into its question")?;
    Ok(changed.rows_affected() > 0)
}
