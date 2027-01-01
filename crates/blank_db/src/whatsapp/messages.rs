//! What was written in a chat, with the calls in between.

use std::collections::HashMap;

use anyhow::Context;
use sqlx::{AssertSqlSafe, PgConnection};

use super::calls::WhatsAppCall;
use super::kept::{kept, select};
use super::{Stored, StoredObject, WhatsAppBy, WhatsAppRow, allowed, read};
use crate::Database;

kept! {
    "whatsapp.messages",
    "id = {}",
    "=id chat from_customer sent_by kind text answers file !at state why @try_again_at $cost \
     campaign number meta_id content login by_agent on_phone template language currency error \
     @delivered_at @read_at @failed_at @edited_at @deleted_at reactions @pinned_at \
     @pinned_until @played_at transcript members counted_as @handed_at made_template page",
    /// One message. It has no `Debug`, so that its words are never printed by accident.
    /// Moments are seconds since 1970 (UTC).
    pub struct WhatsAppMessage {
        pub id: String,
        pub chat: String,
        pub from_customer: bool,
        /// Who wrote it: somebody of the team, or in a group the one who wrote.
        pub sent_by: Option<String>,
        /// The kind of its content, and its words alone.
        pub kind: String,
        pub text: String,
        /// The id of the message it replies to.
        pub answers: Option<String>,
        /// Where its file lies in the workspace's files folder.
        pub file: Option<String>,
        pub at: i64,
        /// `sending`, `accepted`, `held`, `delivered`, `read` or `failed`. Missing on what a
        /// customer wrote.
        pub state: Option<String>,
        pub why: Option<String>,
        pub try_again_at: Option<i64>,
        /// What Meta charged, in ten-thousandths of the currency.
        pub cost: Option<i64>,
        pub campaign: Option<String>,
        pub number: String,
        pub meta_id: Option<String>,
        /// All that it holds, as it is drawn and sent.
        pub content: StoredObject,
        pub login: Option<String>,
        pub by_agent: bool,
        pub on_phone: bool,
        pub template: Option<String>,
        pub language: Option<String>,
        pub currency: Option<String>,
        /// Meta's own number for why it failed.
        pub error: Option<i32>,
        pub delivered_at: Option<i64>,
        pub read_at: Option<i64>,
        pub failed_at: Option<i64>,
        pub edited_at: Option<i64>,
        pub deleted_at: Option<i64>,
        pub reactions: Stored<Vec<serde_json::Value>>,
        pub pinned_at: Option<i64>,
        pub pinned_until: Option<i64>,
        pub played_at: Option<i64>,
        /// The words of a voice message.
        pub transcript: Option<String>,
        /// In a group: how far it got with each member.
        pub members: Stored<Vec<serde_json::Value>>,
        /// What Meta counts it as, such as `marketing`.
        pub counted_as: Option<String>,
        /// When it was handed to Meta. Without an answer of Meta's it may have arrived.
        pub handed_at: Option<i64>,
        /// Meta's id of the template it made of a message that was written without one.
        pub made_template: Option<String>,
        /// The address of the web page whose card stands under it.
        pub page: Option<String>,
    }
}

/// Where in a chat to read. A line is named by the id of its message or call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum WhatsAppPlace {
    /// The newest lines.
    #[default]
    End,
    Before(String),
    After(String),
    /// This line, with as many before it as after it.
    Around(String),
}

/// One line of a chat.
#[derive(Clone, PartialEq)]
pub enum WhatsAppLine {
    Message(Box<WhatsAppMessage>),
    Call(Box<WhatsAppCall>),
}

impl WhatsAppLine {
    pub fn id(&self) -> &str {
        match self {
            Self::Message(message) => &message.id,
            Self::Call(call) => &call.id,
        }
    }
}

/// A part of a chat, the oldest line first.
#[derive(Clone, Default, PartialEq)]
pub struct WhatsAppLines {
    pub lines: Vec<WhatsAppLine>,
    pub more_before: bool,
    pub more_after: bool,
    /// The messages that lines of this part reply to, by their ids.
    pub answered: HashMap<String, WhatsAppMessage>,
}

/// The most lines of a chat one read gives.
const MOST_LINES: u64 = 200;

/// A line's place in its chat: its moment as Postgres writes it, whether it is a message,
/// and its own place. Of one moment, calls come before messages.
type LinePlace = (String, bool, i64);

/// The tables that hold lines, each with the column of its moment.
const MESSAGES: (&str, &str) = ("whatsapp.messages", "at");
const CALLS: (&str, &str) = ("whatsapp.calls", "started_at");

async fn place_of(
    conn: &mut PgConnection,
    chat: &str,
    id: &str,
) -> anyhow::Result<Option<LinePlace>> {
    let message = !id.starts_with("k_");
    let (table, at) = if message { MESSAGES } else { CALLS };
    if !allowed(&mut *conn, table).await? {
        return Ok(None);
    }
    let sql =
        format!("SELECT {at}::text, {message}, place FROM {table} WHERE chat = $1 AND id = $2");
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(chat)
        .bind(id)
        .fetch_optional(conn)
        .await
        .context("find a line of a chat")
}

/// The ids of up to `count` lines before or after a place, the nearest first. Only the
/// lines that are shown are read whole, afterwards.
async fn near(
    conn: &mut PgConnection,
    chat: &str,
    place: Option<&LinePlace>,
    after: bool,
    count: i64,
) -> anyhow::Result<Vec<String>> {
    let (sign, way) = if after { (">", "ASC") } else { ("<", "DESC") };
    let part = |(table, at): (&str, &str), message: bool| {
        let narrowed = match place {
            None => String::new(),
            Some((_, same, _)) if *same == message => {
                format!("AND (t.{at}, t.place) {sign} ($3::timestamptz, $4)")
            }
            // Of the same moment, a message is after a call.
            Some(_) if message == after => format!("AND t.{at} {sign}= $3::timestamptz"),
            Some(_) => format!("AND t.{at} {sign} $3::timestamptz"),
        };
        format!(
            "(SELECT t.id, t.{at} AS at, {message} AS message, t.place FROM {table} t \
               WHERE t.chat = $1 {narrowed} ORDER BY t.{at} {way}, t.place {way} LIMIT $2)"
        )
    };
    // Somebody may see the messages and not the calls.
    let mut parts = Vec::new();
    for (table, message) in [(MESSAGES, true), (CALLS, false)] {
        if allowed(&mut *conn, table.0).await? {
            parts.push(part(table, message));
        }
    }
    if parts.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT id FROM ({}) l ORDER BY at {way}, message {way}, place {way} LIMIT $2",
        parts.join(" UNION ALL "),
    );
    let mut query = sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(chat)
        .bind(count);
    if let Some((at, _, place)) = place {
        query = query.bind(at).bind(place);
    }
    query
        .fetch_all(conn)
        .await
        .context("find the lines of a chat")
}

/// The lines of a chat around a place, with the ones right before and after it that were
/// asked for.
async fn lines(
    conn: &mut PgConnection,
    chat: &str,
    place: &WhatsAppPlace,
    count: u64,
) -> anyhow::Result<WhatsAppLines> {
    let count = count.clamp(1, MOST_LINES) as usize;
    let (before, after, id) = match place {
        WhatsAppPlace::End => (count, 0, None),
        WhatsAppPlace::Before(id) => (count, 0, Some(id)),
        WhatsAppPlace::After(id) => (0, count, Some(id)),
        WhatsAppPlace::Around(id) => (count / 2, count / 2, Some(id)),
    };
    let here = match id {
        None => None,
        Some(id) => match place_of(&mut *conn, chat, id).await? {
            Some(here) => Some(here),
            None => return Ok(WhatsAppLines::default()),
        },
    };
    // One more than asked for tells whether there are more.
    let mut older = near(&mut *conn, chat, here.as_ref(), false, before as i64 + 1).await?;
    let more_before = older.len() > before;
    older.truncate(before);
    let mut newer = match &here {
        None => Vec::new(),
        here => near(&mut *conn, chat, here.as_ref(), true, after as i64 + 1).await?,
    };
    let more_after = newer.len() > after;
    newer.truncate(after);
    let mut ids: Vec<String> = older.into_iter().rev().collect();
    if let WhatsAppPlace::Around(id) = place {
        ids.push(id.clone());
    }
    ids.append(&mut newer);
    let lines = whole(&mut *conn, &ids).await?;
    // The line that was named stands right beside what was asked for.
    Ok(WhatsAppLines {
        more_before: more_before || matches!(place, WhatsAppPlace::After(_)),
        more_after: more_after || matches!(place, WhatsAppPlace::Before(_)),
        answered: answered(&mut *conn, &lines).await?,
        lines,
    })
}

/// Messages and calls by their ids, in the order of the ids.
pub(super) async fn whole(
    conn: &mut PgConnection,
    ids: &[String],
) -> anyhow::Result<Vec<WhatsAppLine>> {
    let messages: Vec<WhatsAppMessage> = by_ids(&mut *conn, ids).await?;
    let calls: Vec<WhatsAppCall> = by_ids(&mut *conn, ids).await?;
    let messages = messages
        .into_iter()
        .map(|m| (m.id.clone(), WhatsAppLine::Message(m.into())));
    let calls = calls
        .into_iter()
        .map(|c| (c.id.clone(), WhatsAppLine::Call(c.into())));
    let mut lines: HashMap<String, WhatsAppLine> = messages.chain(calls).collect();
    Ok(ids.iter().filter_map(|id| lines.remove(id)).collect())
}

/// The messages that these lines reply to.
async fn answered(
    conn: &mut PgConnection,
    lines: &[WhatsAppLine],
) -> anyhow::Result<HashMap<String, WhatsAppMessage>> {
    let ids: Vec<String> = lines
        .iter()
        .filter_map(|line| match line {
            WhatsAppLine::Message(message) => message.answers.clone(),
            WhatsAppLine::Call(_) => None,
        })
        .collect();
    let messages: Vec<WhatsAppMessage> = by_ids(conn, &ids).await?;
    Ok(messages.into_iter().map(|m| (m.id.clone(), m)).collect())
}

/// Rows of a table by their ids.
async fn by_ids<T: WhatsAppRow>(conn: &mut PgConnection, ids: &[String]) -> anyhow::Result<Vec<T>> {
    if ids.is_empty() || !allowed(&mut *conn, T::TABLE).await? {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT {} FROM {} t WHERE t.id = ANY($1)",
        select("t", T::COLUMNS),
        T::TABLE
    );
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(ids)
        .fetch_all(conn)
        .await
        .with_context(|| format!("read rows of {}", T::TABLE))
}

impl Database {
    /// A part of what was written in a chat, with its calls. Nothing for a chat the person
    /// doesn't see.
    pub fn whatsapp_lines(
        &self,
        chat: &str,
        place: WhatsAppPlace,
        count: u64,
    ) -> impl Future<Output = anyhow::Result<WhatsAppLines>> + Send + 'static {
        let (db, chat) = (self.clone(), chat.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                lines(conn, &chat, &place, count).await
            })
            .await
        })
    }

    /// The messages that are pinned in a chat now, the last pinned first.
    pub fn whatsapp_pinned(
        &self,
        chat: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppMessage>>> + Send + 'static {
        let (db, chat) = (self.clone(), chat.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.messages t \
                      WHERE t.chat = $1 AND t.pinned_at IS NOT NULL AND t.deleted_at IS NULL \
                        AND coalesce(t.pinned_until > now(), true) \
                      ORDER BY t.pinned_at DESC",
                    select("t", WhatsAppMessage::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&chat)
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the pinned messages of a chat")
            })
            .await
        })
    }
}
