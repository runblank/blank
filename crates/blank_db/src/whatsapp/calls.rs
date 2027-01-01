//! Calls, in their list and in a chat.

use anyhow::Context;
use sqlx::postgres::{PgRow, Postgres};
use sqlx::{AssertSqlSafe, FromRow, QueryBuilder, Row};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{Stored, WhatsAppBy, WhatsAppRow, read};
use crate::Database;

kept! {
    "whatsapp.calls",
    "id = {}",
    "=id chat from_customer answered taken_by !started_at seconds voicemail recording \
     transcript number meta_id state login @answered_at @ended_at voicemail_file \
     voicemail_seconds lines missed",
    /// One call. It has no `Debug`, so that what was said is never printed by accident.
    /// Moments are seconds since 1970 (UTC).
    pub struct WhatsAppCall {
        pub id: String,
        pub chat: String,
        pub from_customer: bool,
        pub answered: bool,
        /// Who of the team took it or made it.
        pub taken_by: Option<String>,
        pub started_at: i64,
        pub seconds: i32,
        /// The words of the voicemail.
        pub voicemail: Option<String>,
        /// Where its recording lies in the workspace's files folder.
        pub recording: Option<String>,
        pub transcript: Option<String>,
        pub number: String,
        pub meta_id: Option<String>,
        /// `ringing`, `talking` or `ended`. A new one has to say which.
        pub state: String,
        /// Who is on it, once somebody took it or made it.
        pub login: Option<String>,
        pub answered_at: Option<i64>,
        pub ended_at: Option<i64>,
        pub voicemail_file: Option<String>,
        pub voicemail_seconds: Option<i32>,
        /// What was said, line by line.
        pub lines: Stored<Vec<serde_json::Value>>,
        /// Nobody took it, and nobody has called back or written yet.
        pub missed: bool,
    }
}

/// A row with the name and the phone number of its chat.
#[derive(Clone, PartialEq)]
pub struct WhatsAppWith<T> {
    pub row: T,
    /// What the person is called. Empty when only their phone number is known.
    pub person: String,
    pub phone: Option<String>,
}

impl<'r, T: FromRow<'r, PgRow>> FromRow<'r, PgRow> for WhatsAppWith<T> {
    fn from_row(row: &'r PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            person: row.try_get("of_person")?,
            phone: row.try_get("of_phone")?,
            row: T::from_row(row)?,
        })
    }
}

/// Which calls a list is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhatsAppCalls {
    #[default]
    All,
    /// The ones nobody took, with or without a voicemail.
    Missed,
    /// The ones that wait for somebody to take them.
    Ringing,
}

/// Calls by their `started_at`, the newest first. `kind` is `incoming`, `outgoing`,
/// `missed`, `voicemail` or `no_answer`.
impl WhatsAppListed for WhatsAppWith<WhatsAppCall> {
    type Of = WhatsAppCalls;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.calls t JOIN whatsapp.chats c ON c.id = t.chat",
        row: WhatsAppCall::COLUMNS,
        besides: ", c.person AS of_person, c.phone AS of_phone",
        columns: &[
            ("person", "coalesce(nullif(c.person, ''), c.phone)"),
            ("phone", "c.phone"),
            (
                "kind",
                "CASE WHEN t.from_customer AND (t.answered OR t.state <> 'ended') THEN 'incoming' \
                      WHEN t.from_customer AND (t.voicemail IS NOT NULL \
                                                OR t.voicemail_file IS NOT NULL) THEN 'voicemail' \
                      WHEN t.from_customer THEN 'missed' \
                      WHEN t.answered OR t.state <> 'ended' THEN 'outgoing' \
                      ELSE 'no_answer' END",
            ),
            ("number", "t.number"),
            ("taken_by", "t.taken_by"),
            // A call that nobody took is as long as its voicemail.
            (
                "#seconds",
                "CASE WHEN t.from_customer AND NOT t.answered AND t.state = 'ended' \
                      THEN coalesce(t.voicemail_seconds, 0) ELSE t.seconds END",
            ),
            ("@started_at", "t.started_at"),
        ],
        words: "c.person, c.phone",
        order: "t.started_at DESC, t.place DESC",
    };

    fn only(of: &WhatsAppCalls, sql: &mut QueryBuilder<Postgres>) {
        sql.push(match of {
            WhatsAppCalls::All => "true",
            WhatsAppCalls::Missed => "t.from_customer AND NOT t.answered AND t.state = 'ended'",
            WhatsAppCalls::Ringing => "t.from_customer AND t.state = 'ringing' AND t.login IS NULL",
        });
    }
}

impl Database {
    /// The calls that ring or go on, the oldest first.
    pub fn whatsapp_calls_open(
        &self,
        by: WhatsAppBy,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppCall>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.calls t WHERE t.state <> 'ended' ORDER BY t.place",
                    select("t", WhatsAppCall::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(conn)
                    .await
                    .context("read the calls that go on")
            })
            .await
        })
    }
}
