//! The counts on the tabs.

use anyhow::Context;
use sqlx::{AssertSqlSafe, Row};

use super::{WhatsAppBy, read};
use crate::Database;

/// How much there is of everything the person asking sees. What they may not see counts
/// nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppCounts {
    /// Chats that wait for an answer.
    pub not_answered: i64,
    /// Calls nobody took and nobody called back.
    pub missed: i64,
    pub templates: i64,
    pub flows: i64,
    /// Every campaign, and of them the ones that wait for their time and the drafts.
    pub campaigns: i64,
    pub scheduled: i64,
    pub drafts: i64,
    /// Links that open a chat or a call.
    pub links: i64,
    pub ad_greetings: i64,
    /// Every sign-up link, and how many of them are on.
    pub signup_links: i64,
    pub signup_links_on: i64,
    pub products: i64,
}

/// What is counted: in which table, and which rows.
const COUNTED: [(&str, &str); 12] = [
    ("chats", "in_list AND waiting"),
    ("calls", "missed"),
    ("templates", "true"),
    ("flows", "true"),
    ("campaigns", "true"),
    ("campaigns", "state = 'scheduled'"),
    ("campaigns", "state = 'draft'"),
    ("links", "kind IN ('chat', 'call')"),
    ("links", "kind = 'ad greeting'"),
    ("links", "kind = 'sign-up'"),
    ("links", "kind = 'sign-up' AND is_on"),
    ("products", "true"),
];

impl Database {
    /// The counts on the tabs, as the person asking sees them.
    pub fn whatsapp_counts(
        &self,
    ) -> impl Future<Output = anyhow::Result<WhatsAppCounts>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let tables: Vec<&str> = COUNTED.iter().map(|(table, _)| *table).collect();
                let may: Vec<bool> = sqlx::query_scalar(
                    "SELECT has_table_privilege('whatsapp.' || t, 'SELECT') \
                       FROM unnest($1::text[]) WITH ORDINALITY u (t, n) ORDER BY n",
                )
                .bind(&tables)
                .fetch_all(&mut *conn)
                .await
                .context("ask which WhatsApp tables may be read")?;
                let counts: Vec<String> = COUNTED
                    .iter()
                    .zip(may)
                    .map(|((table, which), may)| match may {
                        true => format!("(SELECT count(*) FROM whatsapp.{table} WHERE {which})"),
                        false => "0::bigint".to_string(),
                    })
                    .collect();
                let sql = format!("SELECT {}", counts.join(", "));
                let row = sqlx::query(AssertSqlSafe(sql))
                    .fetch_one(&mut *conn)
                    .await
                    .context("count what WhatsApp holds")?;
                let count = |at: usize| row.try_get::<i64, _>(at).context("read a count");
                Ok(WhatsAppCounts {
                    not_answered: count(0)?,
                    missed: count(1)?,
                    templates: count(2)?,
                    flows: count(3)?,
                    campaigns: count(4)?,
                    scheduled: count(5)?,
                    drafts: count(6)?,
                    links: count(7)?,
                    ad_greetings: count(8)?,
                    signup_links: count(9)?,
                    signup_links_on: count(10)?,
                    products: count(11)?,
                })
            })
            .await
        })
    }
}
