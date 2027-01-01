//! The list of chats, and what stands around one chat.

use anyhow::Context;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{StoredObject, WhatsAppBy, WhatsAppRow, read};
use crate::Database;

kept! {
    "whatsapp.chats",
    "id = {}",
    "=id person phone username number is_group @customer_wrote_at @can_write_until \
     @may_call_until @blocked_at @code_changed_at @offers_stopped_at @free_until from_ad \
     waiting meta_id ad @from_ad_at unanswered_calls @asked_to_call_at unread @seen_at \
     !last_at last_message last_call in_list @read_as_offer_at",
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
        pub asked_to_call_at: Option<i64>,
        pub unread: i32,
        pub seen_at: Option<i64>,
        /// The newest line: a message or a call, by its id.
        pub last_at: i64,
        pub last_message: Option<String>,
        pub last_call: Option<String>,
        /// False while it only holds messages of campaigns.
        pub in_list: bool,
        pub read_as_offer_at: Option<i64>,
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

impl Database {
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
