//! Who can get the link to a group: everybody with a phone number who isn't in it.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::people::{MOST_PEOPLE, people_of, phone_lists, words_of};
use super::{WhatsAppBy, WhatsAppPart, read};
use crate::Database;

/// Somebody who can get the link to a group. It has no `Debug`, so that nobody's name or phone
/// number is printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppLinkPerson {
    pub person: String,
    pub phone: String,
    /// When they last wrote to the group's number, as long as it can still answer them freely.
    /// In seconds since 1970 (UTC).
    pub wrote_at: Option<i64>,
}

/// The people of the chats and of the owner's lists, each once, without who is in the group and
/// who was removed from it, because they can't come back by link.
const CAN_GET_IT: &str = "
, in_chats AS (
    SELECT regexp_replace(c.phone, '\\D', '', 'g') AS digits,
           (array_agg(c.person ORDER BY c.person = '', c.last_at DESC NULLS LAST))[1] AS person,
           min(c.phone) AS phone,
           max(c.customer_wrote_at) FILTER (WHERE c.number = g.number
                                              AND c.can_write_until > now()) AS wrote_at
      FROM whatsapp.chats c, whatsapp.groups g
     WHERE g.id = $1 AND c.phone IS NOT NULL AND NOT c.is_group
     GROUP BY 1
), can AS (
    SELECT digits, coalesce(p.person, nullif(c.person, ''), c.phone) AS person,
           coalesce(c.phone, p.phone) AS phone, c.wrote_at
      FROM people p FULL JOIN in_chats c USING (digits)
     WHERE digits NOT IN (SELECT regexp_replace(m.phone, '\\D', '', 'g')
                            FROM whatsapp.group_members m
                           WHERE m.group_id = $1 AND m.phone IS NOT NULL
                             AND m.state IN ('in', 'removed'))
)";

impl Database {
    /// A part of who can get the link to the group with this id: first who wrote in the last
    /// 24 hours, then by name.
    pub fn whatsapp_link_people(
        &self,
        group: &str,
        search: Option<&str>,
        from: u64,
        count: u64,
    ) -> impl Future<Output = anyhow::Result<WhatsAppPart<WhatsAppLinkPerson>>> + Send + 'static
    {
        let (db, group) = (self.clone(), group.to_string());
        let words = words_of(search);
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let people = people_of(&phone_lists(&mut *conn).await?);
                let found = "concat_ws(' ', person, phone, digits) ILIKE ALL ($2)";
                let (all, total): (i64, i64) = sqlx::query_as(AssertSqlSafe(format!(
                    "{people}{CAN_GET_IT} \
                     SELECT count(*), count(*) FILTER (WHERE {found}) FROM can"
                )))
                .bind(&group)
                .bind(&words)
                .fetch_one(&mut *conn)
                .await
                .context("count who can get the link to a group")?;
                let rows: Vec<(String, String, Option<i64>)> =
                    sqlx::query_as(AssertSqlSafe(format!(
                        "{people}{CAN_GET_IT} \
                         SELECT person, phone, floor(extract(epoch FROM wrote_at))::bigint \
                           FROM can WHERE {found} \
                          ORDER BY wrote_at IS NULL, person, digits LIMIT $3 OFFSET $4"
                    )))
                    .bind(&group)
                    .bind(&words)
                    .bind(count.min(MOST_PEOPLE) as i64)
                    .bind(i64::try_from(from).unwrap_or(i64::MAX))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read who can get the link to a group")?;
                let rows = rows.into_iter();
                let person = |(person, phone, wrote_at)| WhatsAppLinkPerson {
                    person,
                    phone,
                    wrote_at,
                };
                Ok(WhatsAppPart {
                    rows: rows.map(person).collect(),
                    from,
                    total: total.unsigned_abs(),
                    all: all.unsigned_abs(),
                })
            })
            .await
        })
    }
}
