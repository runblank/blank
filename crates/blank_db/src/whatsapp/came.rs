//! What Meta reports: who wrote, what they wrote and how far a message got. Meta tells it
//! late, twice and in any order, so a row comes in once and a state only moves forward.

use anyhow::Context;
use sqlx::{AssertSqlSafe, PgConnection};

use super::kept::{add_many, by_meta_id, save, select};
use super::{WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppRow, read, write};
use crate::Database;

/// What became of a message's state when Meta reported one.
#[derive(Clone, PartialEq)]
pub enum WhatsAppMoved {
    /// Blank doesn't know the message, or not yet.
    Unknown,
    /// It was there already, or further.
    Same,
    Moved(Box<WhatsAppMessage>),
}

/// How far a state is. Meta holds some messages until it has seen how the first people react,
/// and then accepts them. What arrived can't fail any more, in whatever order Meta tells it.
fn far(state: &str) -> Option<u8> {
    Some(match state {
        "sending" => 0,
        "held" => 1,
        "accepted" => 2,
        "failed" => 3,
        "delivered" => 4,
        "read" => 5,
        _ => return None,
    })
}

/// Whether a message goes from one state to another.
fn moves(from: Option<&str>, to: &str) -> bool {
    matches!((from.and_then(far), far(to)), (Some(from), Some(to)) if from < to)
}

/// Whether Blank gave a message up and Meta hasn't said a word about it. Whatever Meta says
/// then is how it stands.
fn given_up(message: &WhatsAppMessage) -> bool {
    message.state.as_deref() == Some("failed")
        && message.meta_id.is_none()
        && message.error.is_none()
}

/// Takes in how far a message got at this moment, and gives whether it got further.
pub(super) fn move_on(message: &mut WhatsAppMessage, state: &str, at: i64) -> bool {
    let before = match given_up(message) {
        true => Some("sending"),
        false => message.state.as_deref(),
    };
    let moved = moves(before, state);
    // A read message was delivered, also when Meta tells that later.
    let late = state == "delivered" && before == Some("read");
    if moved && message.state.as_deref() == Some("failed") {
        (message.failed_at, message.error) = (None, None);
        (message.why, message.try_again_at) = (None, None);
    }
    let moment = match state {
        "delivered" => &mut message.delivered_at,
        "read" => &mut message.read_at,
        "failed" => &mut message.failed_at,
        _ => &mut None,
    };
    if moved || late {
        *moment = Some(moment.map_or(at, |known: i64| known.min(at)));
    }
    if moved {
        if state == "read" {
            message.delivered_at = message.delivered_at.or(Some(at));
        }
        message.state = Some(state.to_string());
    }
    moved
}

/// The chats with somebody, by Meta's id of them or their phone number on one number, or by
/// their username when nothing else of them is known. The best comes first. They stay locked
/// until the change is through.
pub(super) async fn find(
    conn: &mut PgConnection,
    who: &WhatsAppChat,
) -> anyhow::Result<Vec<WhatsAppChat>> {
    let sql = format!(
        "SELECT {} FROM whatsapp.chats t \
          WHERE t.number = $1 AND (t.meta_id = $2 OR t.phone = $3 \
                OR t.username = $4 AND t.meta_id IS NULL AND t.phone IS NULL) \
          ORDER BY t.meta_id = $2 DESC NULLS LAST, t.phone = $3 DESC NULLS LAST, t.place \
            FOR UPDATE",
        select("t", WhatsAppChat::COLUMNS)
    );
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(&who.number)
        .bind(&who.meta_id)
        .bind(&who.phone)
        .bind(&who.username)
        .fetch_all(conn)
        .await
        .context("look for the chat of somebody")
}

/// The chat of somebody, as [`Database::whatsapp_chat_of`] says.
pub(super) async fn chat_of(
    conn: &mut PgConnection,
    who: &WhatsAppChat,
) -> anyhow::Result<WhatsAppChat> {
    if who.meta_id.is_none() && who.phone.is_none() && who.username.is_none() {
        anyhow::bail!("a chat with nobody can't be found or made");
    }
    // When somebody else makes the same chat at this moment, it is there the second time.
    for _ in 0..2 {
        let found = find(&mut *conn, who).await?;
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
        let made = add_many(&mut *conn, std::slice::from_ref(who), true).await?;
        if let Some(chat) = made.into_iter().next() {
            return Ok(chat);
        }
    }
    anyhow::bail!("a chat could neither be found nor made")
}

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
    /// number, or by their username when nothing else of them is known. A new one is made
    /// when there is none, and what wasn't known is filled in.
    pub fn whatsapp_chat_of(
        &self,
        who: WhatsAppChat,
    ) -> impl Future<Output = anyhow::Result<WhatsAppChat>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                chat_of(conn, &who).await
            })
            .await
        })
    }

    /// Meta says how far a message got. `more` fills in what Meta says besides, such as why
    /// it failed or what it cost, and only runs when the message moves.
    pub fn whatsapp_message_moved(
        &self,
        meta_id: &str,
        state: &str,
        at: i64,
        more: impl FnOnce(&mut WhatsAppMessage) + Send + 'static,
    ) -> impl Future<Output = anyhow::Result<WhatsAppMoved>> + Send + 'static {
        let (db, meta_id, state) = (self.clone(), meta_id.to_string(), state.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let found = by_meta_id::<WhatsAppMessage>(&mut *conn, &meta_id, true).await?;
                let Some(before) = found else {
                    return Ok(WhatsAppMoved::Unknown);
                };
                let mut message = before.clone();
                let moved = move_on(&mut message, &state, at);
                if moved {
                    more(&mut message);
                }
                save(
                    &mut *conn,
                    std::slice::from_ref(&before.id),
                    &before,
                    &message,
                )
                .await?;
                Ok(match moved {
                    true => WhatsAppMoved::Moved(message.into()),
                    false => WhatsAppMoved::Same,
                })
            })
            .await
        })
    }

    /// The messages that still wait to go to Meta, the longest waiting first. One of a campaign
    /// that was handed over already may have arrived, and isn't among them.
    pub fn whatsapp_sending(
        &self,
        count: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppMessage>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.messages t WHERE t.state = 'sending' \
                        AND (t.campaign IS NULL OR t.handed_at IS NULL) \
                      ORDER BY t.place LIMIT $1",
                    select("t", WhatsAppMessage::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(i64::from(count))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the messages that wait to be sent")
            })
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The state after Meta said all this in this order.
    fn after(said: &[&'static str]) -> &'static str {
        let mut now = "sending";
        for next in said {
            if moves(Some(now), next) {
                now = next;
            }
        }
        now
    }

    #[test]
    fn a_state_only_moves_forward() {
        assert_eq!(after(&["accepted", "delivered", "read"]), "read");
        assert_eq!(after(&["read", "delivered", "accepted"]), "read");
        assert_eq!(after(&["accepted", "delivered", "failed"]), "delivered");
        assert_eq!(after(&["failed", "delivered", "accepted"]), "delivered");
        assert_eq!(after(&["failed", "accepted"]), "failed");
        assert_eq!(after(&["held", "accepted"]), "accepted");
        assert_eq!(after(&["accepted", "held"]), "accepted");
        assert_eq!(after(&["something new"]), "sending");
        // What a customer wrote has no state.
        assert!(!moves(None, "read"));
    }

    #[test]
    fn what_was_given_up_stands_as_meta_says_later() {
        let given_up = WhatsAppMessage {
            state: Some("failed".to_string()),
            failed_at: Some(400),
            ..WhatsAppMessage::default()
        };
        for state in ["accepted", "read"] {
            let mut message = given_up.clone();
            assert!(move_on(&mut message, state, 100));
            assert_eq!(message.state.as_deref(), Some(state));
            assert_eq!(message.failed_at, None);
        }
        let mut refused = WhatsAppMessage {
            error: Some(131_026),
            ..given_up.clone()
        };
        assert!(!move_on(&mut refused, "accepted", 100));
        let mut failed = given_up;
        assert!(move_on(&mut failed, "failed", 100));
        assert_eq!(failed.failed_at, Some(100));
    }
}
