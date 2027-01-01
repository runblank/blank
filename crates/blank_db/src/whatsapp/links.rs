//! Links that open a chat or a call, greetings for ads, and links to sign up for offers.

use anyhow::Context;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{StoredObject, WhatsAppBy, WhatsAppRow, read, write};
use crate::Database;

kept! {
    "whatsapp.links",
    "place = {}::text::bigint",
    "=place kind name number address text opened signed_up meta_id is_on !edited_at content",
    /// One link, ad greeting or sign-up link. Moments are seconds since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppLink {
        /// Its id.
        pub place: i64,
        /// `chat`, `call`, `ad greeting` or `sign-up`.
        pub kind: String,
        pub name: String,
        /// Missing only on an ad greeting, which belongs to no single number.
        pub number: Option<String>,
        pub address: Option<String>,
        /// The first message, the greeting, or what the sign-up link says.
        pub text: String,
        pub opened: i32,
        pub signed_up: i32,
        pub meta_id: Option<String>,
        pub is_on: bool,
        pub edited_at: i64,
        /// What only its kind has.
        pub content: StoredObject,
    }
}

/// Which links a list is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhatsAppLinks {
    /// The ones that open a chat or a call.
    #[default]
    Open,
    AdGreetings,
    SignUp,
}

/// Links by their `edited_at`, the newest first.
impl WhatsAppListed for WhatsAppLink {
    type Of = WhatsAppLinks;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.links t",
        row: WhatsAppLink::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("text", "nullif(t.text, '')"),
            ("kind", "t.kind"),
            ("number", "t.number"),
            ("is_on", "t.is_on"),
            ("#signed_up", "t.signed_up"),
            ("@edited_at", "t.edited_at"),
        ],
        words: "t.name, t.text",
        order: "t.edited_at DESC, t.place DESC",
    };

    fn only(of: &WhatsAppLinks, sql: &mut QueryBuilder<Postgres>) {
        sql.push(of.kinds());
    }
}

impl WhatsAppLinks {
    /// Which rows belong to the list.
    fn kinds(self) -> &'static str {
        match self {
            WhatsAppLinks::Open => "t.kind IN ('chat', 'call')",
            WhatsAppLinks::AdGreetings => "t.kind = 'ad greeting'",
            WhatsAppLinks::SignUp => "t.kind = 'sign-up'",
        }
    }
}

impl Database {
    /// The link, ad greeting or sign-up link with this name, however it is written.
    pub fn whatsapp_link_named(
        &self,
        by: WhatsAppBy,
        of: WhatsAppLinks,
        name: &str,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppLink>>> + Send + 'static {
        let (db, name) = (self.clone(), name.trim().to_string());
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.links t WHERE {} AND lower(t.name) = lower($1)",
                    select("t", WhatsAppLink::COLUMNS),
                    of.kinds()
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&name)
                    .fetch_optional(&mut *conn)
                    .await
                    .context("look for a WhatsApp link by its name")
            })
            .await
        })
    }

    /// How many links that open a chat a number has.
    pub fn whatsapp_chat_links(
        &self,
        number: &str,
    ) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let (db, number) = (self.clone(), number.to_string());
        self.run(async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM whatsapp.links WHERE number = $1 AND kind = 'chat'",
            )
            .bind(&number)
            .fetch_one(db.core())
            .await
            .context("count the links of a WhatsApp number")?;
            Ok(count.unsigned_abs())
        })
    }

    /// Notes which link somebody came through when what they wrote begins with its first
    /// message, and counts the people of that link. Of two links with the same message it is
    /// the older one.
    pub fn whatsapp_through_link(
        &self,
        message: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, message) = (self.clone(), message.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let link: Option<i64> = sqlx::query_scalar(
                    "SELECT l.place FROM whatsapp.messages m \
                       JOIN whatsapp.chats c ON c.id = m.chat AND NOT c.is_group \
                       JOIN whatsapp.links l ON l.number = m.number AND l.kind = 'chat' \
                        AND l.text <> '' AND starts_with(ltrim(m.text), l.text) \
                      WHERE m.id = $1 AND m.from_customer AND m.link IS NULL \
                      ORDER BY length(l.text) DESC, l.place LIMIT 1",
                )
                .bind(&message)
                .fetch_optional(&mut *conn)
                .await
                .context("look for the link somebody came through")?;
                let Some(link) = link else { return Ok(()) };
                // Links are counted one after the other, or two people at once are one.
                sqlx::query("SELECT FROM whatsapp.links WHERE place = $1 FOR UPDATE")
                    .bind(link)
                    .execute(&mut *conn)
                    .await
                    .context("hold a link while its people are counted")?;
                sqlx::query("UPDATE whatsapp.messages SET link = $1 WHERE id = $2")
                    .bind(link)
                    .bind(&message)
                    .execute(&mut *conn)
                    .await
                    .context("note the link of a message")?;
                sqlx::query(
                    "UPDATE whatsapp.links SET opened = \
                            (SELECT count(DISTINCT chat) FROM whatsapp.messages WHERE link = $1) \
                      WHERE place = $1",
                )
                .bind(link)
                .execute(&mut *conn)
                .await
                .context("count the people who came through a link")?;
                Ok(())
            })
            .await
        })
    }
}
