//! Two chats that turn out to be with the same person.

use anyhow::Context;
use sqlx::PgConnection;

/// What names a chat.
const IN_A_CHAT: [&str; 5] = [
    "messages",
    "calls",
    "flow_answers",
    "payments",
    "campaign_people",
];

/// Moves everything of one chat into another of the same number and takes the empty one out.
pub(super) async fn join(conn: &mut PgConnection, into: &str, gone: &str) -> anyhow::Result<()> {
    for table in IN_A_CHAT {
        let sql = format!("UPDATE whatsapp.{table} SET chat = $1 WHERE chat = $2");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(into)
            .bind(gone)
            .execute(&mut *conn)
            .await
            .with_context(|| format!("move the {table} of a chat"))?;
    }
    let sql = "UPDATE whatsapp.chats c \
            SET customer_wrote_at = greatest(c.customer_wrote_at, g.customer_wrote_at), \
                can_write_until = greatest(c.can_write_until, g.can_write_until), \
                may_call_until = greatest(c.may_call_until, g.may_call_until), \
                asked_to_call_at = greatest(c.asked_to_call_at, g.asked_to_call_at), \
                call_answer_at = greatest(c.call_answer_at, g.call_answer_at), \
                blocked_at = coalesce(c.blocked_at, g.blocked_at), \
                offers_stopped_at = coalesce(c.offers_stopped_at, g.offers_stopped_at), \
                free_until = greatest(c.free_until, g.free_until), \
                username = coalesce(g.username, c.username), \
                person = coalesce(nullif(c.person, ''), g.person), \
                code = coalesce(g.code, c.code), \
                ad = coalesce(c.ad, g.ad), from_ad = coalesce(c.from_ad, g.from_ad), \
                from_ad_at = coalesce(c.from_ad_at, g.from_ad_at), \
                unread = c.unread + g.unread, in_list = c.in_list OR g.in_list, \
                last_at = CASE WHEN g.last_at > c.last_at THEN g.last_at ELSE c.last_at END, \
                last_message = CASE WHEN g.last_at > c.last_at THEN g.last_message \
                                    ELSE c.last_message END, \
                last_call = CASE WHEN g.last_at > c.last_at THEN g.last_call \
                                 ELSE c.last_call END, \
                waiting = CASE WHEN g.last_at > c.last_at THEN g.waiting ELSE c.waiting END \
           FROM whatsapp.chats g WHERE c.id = $1 AND g.id = $2";
    // A picture that still has to be fetched belongs to the ad of the chat that stays.
    let picture = "DELETE FROM blank_core.whatsapp_files WHERE chat = $2 AND chat <> $1";
    let empty = "DELETE FROM whatsapp.chats WHERE id = $2 AND id <> $1";
    for sql in [sql, picture, empty] {
        sqlx::query(sql)
            .bind(into)
            .bind(gone)
            .execute(&mut *conn)
            .await
            .context("make two chats with the same person one")?;
    }
    Ok(())
}
