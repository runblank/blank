//! How many people the business wrote to first. Meta allows only so many in 24 hours, over
//! all numbers together.

use anyhow::Context;

use crate::Database;

/// The people written to first in the last 24 hours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppFirst {
    pub people: u32,
    /// Whether the one that was asked about is among them, and doesn't count again.
    pub among: bool,
}

impl Database {
    /// Counts the people who got a template in the last 24 hours without having written in the
    /// 24 hours before it. `who` is a phone number, or Meta's id of somebody without one.
    pub fn whatsapp_written_first(
        &self,
        who: &str,
    ) -> impl Future<Output = anyhow::Result<WhatsAppFirst>> + Send + 'static {
        let (db, who) = (self.clone(), who.to_string());
        self.run(async move {
            let (people, among): (i64, bool) = sqlx::query_as(
                "SELECT count(DISTINCT p.who), coalesce(bool_or(p.who = $1), false) \
                   FROM whatsapp.messages m \
                   JOIN whatsapp.chats c ON c.id = m.chat AND NOT c.is_group \
                  CROSS JOIN LATERAL (SELECT coalesce(c.phone, c.meta_id, c.id)) AS p (who) \
                  WHERE m.template IS NOT NULL AND NOT m.from_customer \
                    AND m.at > now() - interval '24 hours' AND m.state <> 'failed' \
                    AND NOT EXISTS (SELECT 1 FROM whatsapp.messages i \
                                     WHERE i.chat = m.chat AND i.from_customer \
                                       AND i.kind NOT IN ('system', 'group_news') \
                                       AND i.at <= m.at AND i.at > m.at - interval '24 hours')",
            )
            .bind(&who)
            .fetch_one(db.core())
            .await
            .context("count the people written to first")?;
            let people = u32::try_from(people).unwrap_or(u32::MAX);
            Ok(WhatsAppFirst { people, among })
        })
    }
}
