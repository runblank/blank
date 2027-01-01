//! Who a campaign is for: people of one of the owner's own lists. Postgres works it out, as
//! the person who asks, and only the part that is shown is read.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::people::phone_lists;
use super::{WhatsAppBy, read};
use crate::{Database, quote_identifier};

/// One of the owner's lists that a campaign can go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppPhoneList {
    pub id: String,
    pub name: String,
    /// The column with the phone numbers.
    pub phone: String,
    /// How many different people it holds.
    pub people: u64,
}

impl Database {
    /// The lists of the person who asks that have a column with phone numbers.
    pub fn whatsapp_phone_lists(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppPhoneList>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let mut lists = Vec::new();
                for list in phone_lists(&mut *conn).await? {
                    let sql = format!(
                        "SELECT count(DISTINCT digits) + count(*) FILTER (WHERE digits IS NULL) \
                           FROM (SELECT nullif(regexp_replace({}::text, '\\D', '', 'g'), '') \
                                   FROM org.{}) p (digits)",
                        quote_identifier(&list.phone),
                        quote_identifier(&list.view),
                    );
                    let people: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
                        .fetch_one(&mut *conn)
                        .await
                        .context("count the people of a list")?;
                    lists.push(WhatsAppPhoneList {
                        id: list.view,
                        name: list.name,
                        phone: list.phone,
                        people: people.unsigned_abs(),
                    });
                }
                Ok(lists)
            })
            .await
        })
    }
}
