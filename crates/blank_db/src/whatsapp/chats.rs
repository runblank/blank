//! The list of chats, and what stands around one chat.

use std::collections::HashMap;

use anyhow::Context;
use sqlx::postgres::{PgConnection, Postgres};
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed, part};
use super::kept::{kept, select};
use super::messages::{WhatsAppLine, WhatsAppMessage, whole};
use super::{
    StoredObject, WhatsAppBy, WhatsAppFind, WhatsAppPart, WhatsAppPayment, WhatsAppRow, allowed,
    read, write,
};
use crate::Database;

kept! {
    "whatsapp.chats",
    "id = {}",
    "=id person phone username number is_group @customer_wrote_at @can_write_until \
     @may_call_until @blocked_at @code_changed_at @offers_stopped_at @free_until from_ad \
     waiting meta_id ad @from_ad_at unanswered_calls @asked_to_call_at \
     @asked_to_call_before @call_answer_at unread @seen_at \
     !last_at last_message last_call in_list @read_as_offer_at @review_asked_at code",
    /// One chat: a person or a group on one number. It has no `Debug`, so that nobody's name
    /// or phone number is printed by accident. Moments are seconds since 1970 (UTC).
    pub struct WhatsAppChat {
        pub id: String,
        pub person: String,
        /// With its country code and no spaces. Missing when only a username is known.
        pub phone: Option<String>,
        pub username: Option<String>,
        pub number: String,
        pub is_group: bool,
        pub customer_wrote_at: Option<i64>,
        /// Until when anything can be written. Missing or past: only a template.
        pub can_write_until: Option<i64>,
        /// The largest number when they allowed calls for good.
        pub may_call_until: Option<i64>,
        pub blocked_at: Option<i64>,
        pub code_changed_at: Option<i64>,
        pub offers_stopped_at: Option<i64>,
        pub free_until: Option<i64>,
        pub from_ad: Option<String>,
        /// Nobody has answered yet.
        pub waiting: bool,
        /// Meta's own id of the person or group.
        pub meta_id: Option<String>,
        pub ad: Option<StoredObject>,
        pub from_ad_at: Option<i64>,
        pub unanswered_calls: i32,
        /// When they were last asked whether the business may call, and the time before that.
        pub asked_to_call_at: Option<i64>,
        pub asked_to_call_before: Option<i64>,
        /// When they last answered that.
        pub call_answer_at: Option<i64>,
        pub unread: i32,
        pub seen_at: Option<i64>,
        /// The newest line: a message or a call, by its id.
        pub last_at: i64,
        pub last_message: Option<String>,
        pub last_call: Option<String>,
        /// False while it only holds messages of campaigns.
        pub in_list: bool,
        pub read_as_offer_at: Option<i64>,
        /// When somebody asked Meta to look at that again.
        pub review_asked_at: Option<i64>,
        /// Stands for their security code, and is another one once that changes.
        pub code: Option<String>,
    }
}

/// Which chats a list is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum WhatsAppChats {
    /// The ones that stand in the list of chats.
    #[default]
    Listed,
    /// Also the ones that only hold messages of campaigns.
    All,
    /// The ones this number has blocked.
    Blocked(String),
}

/// Chats by their newest line, the newest first.
impl WhatsAppListed for WhatsAppChat {
    type Of = WhatsAppChats;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.chats t",
        row: WhatsAppChat::COLUMNS,
        besides: "",
        columns: &[
            (
                "person",
                "coalesce(nullif(t.person, ''), t.phone, t.username)",
            ),
            ("phone", "t.phone"),
            ("number", "t.number"),
            ("is_group", "t.is_group"),
            ("waiting", "t.waiting"),
            ("@last_at", "t.last_at"),
            ("@blocked_at", "t.blocked_at"),
        ],
        words: "t.person, t.phone, '@' || t.username",
        order: "t.last_at DESC, t.place DESC",
    };

    fn only(of: &WhatsAppChats, sql: &mut QueryBuilder<Postgres>) {
        match of {
            WhatsAppChats::Listed => sql.push("t.in_list"),
            WhatsAppChats::All => sql.push("true"),
            WhatsAppChats::Blocked(number) => sql
                .push("t.blocked_at IS NOT NULL AND t.number = ")
                .push_bind(number.clone()),
        };
    }
}

/// One chat as the list shows it.
#[derive(Clone, PartialEq)]
pub struct WhatsAppChatLine {
    pub chat: WhatsAppChat,
    /// Its newest line, or the newest message that the search found.
    pub line: Option<WhatsAppLine>,
    /// What was paid after that, in the smallest unit of this currency.
    pub paid: Option<(i64, String)>,
}

impl Database {
    /// Meta read the messages it made this template of as offers, by its id of it. Gives the
    /// chats they stand in, which is none when there is no such message, or not yet.
    pub fn whatsapp_read_as_offer(
        &self,
        made_template: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let (db, made_template) = (self.clone(), made_template.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "UPDATE whatsapp.chats c \
                        SET read_as_offer_at = greatest(c.read_as_offer_at, m.at), \
                            review_asked_at = CASE WHEN m.at <= c.read_as_offer_at \
                                                   THEN c.review_asked_at END \
                       FROM (SELECT chat, max(at) AS at FROM whatsapp.messages \
                              WHERE made_template = $1 GROUP BY chat) m \
                      WHERE c.id = m.chat RETURNING c.id",
                )
                .bind(&made_template)
                .fetch_all(&mut *conn)
                .await
                .context("keep that Meta read messages as offers")
            })
            .await
        })
    }

    /// A part of the list of chats, the newest first. A search also looks in the messages,
    /// and finds chats that only hold messages of campaigns.
    pub fn whatsapp_chats(
        &self,
        asked: WhatsAppFind,
    ) -> impl Future<Output = anyhow::Result<WhatsAppPart<WhatsAppChatLine>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let words = crate::finds::search_words(asked.find.search.as_deref());
            let of = match words.is_empty() {
                true => WhatsAppChats::Listed,
                false => WhatsAppChats::All,
            };
            let found = match words.is_empty() {
                true => Vec::new(),
                false => found_in_messages(&db, &words).await?,
            };
            read(&db, WhatsAppBy::Person, async |conn| {
                let found = seen(&mut *conn, &found).await?;
                let chats: Vec<String> = found.keys().cloned().collect();
                let part = part::<WhatsAppChat>(&mut *conn, &of, &asked, &chats).await?;
                let shown = |chat: &WhatsAppChat| {
                    let found = found.get(&chat.id).or(chat.last_message.as_ref());
                    found.or(chat.last_call.as_ref()).cloned()
                };
                let ids: Vec<String> = part.rows.iter().filter_map(shown).collect();
                let lines = whole(&mut *conn, &ids).await?;
                let others = part.rows.iter().map(|chat| chat.id.clone());
                let others = others.filter(|id| !found.contains_key(id)).collect();
                let mut paid = paid_last(&mut *conn, others).await?;
                let mut lines: HashMap<String, WhatsAppLine> = lines
                    .into_iter()
                    .map(|line| (line.id().to_string(), line))
                    .collect();
                Ok(WhatsAppPart {
                    from: part.from,
                    total: part.total,
                    all: part.all,
                    rows: part
                        .rows
                        .into_iter()
                        .map(|chat| WhatsAppChatLine {
                            line: shown(&chat).and_then(|id| lines.remove(&id)),
                            paid: paid.remove(&chat.id),
                            chat,
                        })
                        .collect(),
                })
            })
            .await
        })
    }

    /// The chat of a number with this phone number, when there is one.
    pub fn whatsapp_chat_with(
        &self,
        by: WhatsAppBy,
        number: &str,
        phone: &str,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppChat>>> + Send + 'static {
        let (db, number, phone) = (self.clone(), number.to_string(), phone.to_string());
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.chats t WHERE t.number = $1 AND t.phone = $2",
                    select("t", WhatsAppChat::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&number)
                    .bind(&phone)
                    .fetch_optional(&mut *conn)
                    .await
                    .context("look a chat up by its phone number")
            })
            .await
        })
    }
}

/// What was paid in these chats after their newest line, as far as the person sees payments.
async fn paid_last(
    conn: &mut PgConnection,
    chats: Vec<String>,
) -> anyhow::Result<HashMap<String, (i64, String)>> {
    if !allowed(&mut *conn, WhatsAppPayment::TABLE).await? {
        return Ok(HashMap::new());
    }
    let rows: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (p.chat) p.chat, p.amount, p.currency \
           FROM whatsapp.payments p JOIN whatsapp.chats c ON c.id = p.chat \
          WHERE p.chat = ANY($1) AND p.paid_at >= c.last_at \
          ORDER BY p.chat, p.paid_at DESC",
    )
    .bind(chats)
    .fetch_all(conn)
    .await
    .context("read what was paid last in chats")?;
    let paid = rows.into_iter();
    Ok(paid
        .map(|(chat, amount, currency)| (chat, (amount, currency)))
        .collect())
}

/// For each chat the newest message that has every word, or words that begin with them.
/// Postgres doesn't use its index of words behind a rule about rows, so Blank looks in the
/// numbers this person sees, and [`seen`] asks for what was found as the person.
async fn found_in_messages(db: &Database, words: &[String]) -> anyhow::Result<Vec<String>> {
    let numbers: Vec<String> = read(db, WhatsAppBy::Person, async |conn| {
        sqlx::query_scalar("SELECT name FROM whatsapp.numbers")
            .fetch_all(conn)
            .await
            .context("read the numbers a person sees")
    })
    .await?;
    sqlx::query_scalar(
        "SELECT id FROM ( \
           SELECT DISTINCT ON (m.chat) m.id FROM whatsapp.messages m \
            WHERE to_tsvector('simple', left(m.text, 20000)) @@ ( \
                    SELECT coalesce(string_agg('(' || q || ':*)', ' & '), '')::tsquery \
                      FROM (SELECT plainto_tsquery('simple', w)::text AS q FROM unnest($1) w) p \
                     WHERE q <> '') \
              AND m.number = ANY($2) AND m.deleted_at IS NULL \
            ORDER BY m.chat, m.at DESC, m.place DESC) f",
    )
    .bind(words)
    .bind(&numbers)
    .fetch_all(db.core())
    .await
    .context("search the words of the messages")
}

/// The messages among these that the person sees, by their chats.
async fn seen(
    conn: &mut PgConnection,
    messages: &[String],
) -> anyhow::Result<HashMap<String, String>> {
    if messages.is_empty() || !allowed(&mut *conn, WhatsAppMessage::TABLE).await? {
        return Ok(HashMap::new());
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT m.chat, m.id FROM whatsapp.messages m WHERE m.id = ANY($1)")
            .bind(messages)
            .fetch_all(conn)
            .await
            .context("read the messages a search found")?;
    Ok(rows.into_iter().collect())
}
