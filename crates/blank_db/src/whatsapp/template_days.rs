//! Counting what became of the messages of each template: from the messages that are here, and
//! from what Meta counted of all of them. Both count by the days of UTC, and nothing that was
//! counted once goes down again.

use anyhow::Context;
use sqlx::PgConnection;

use super::{WhatsAppBy, WhatsAppTemplateDay, read, write};
use crate::Database;

/// A template whose days Meta can be asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppTemplateAtMeta {
    pub meta_id: String,
    pub name: String,
    pub language: String,
    pub category: String,
}

/// Meta's id, the name, the language and the category of one, as Postgres gives them.
type AtMeta = (String, String, String, String);

impl From<AtMeta> for WhatsAppTemplateAtMeta {
    fn from((meta_id, name, language, category): AtMeta) -> Self {
        WhatsAppTemplateAtMeta {
            meta_id,
            name,
            language,
            category,
        }
    }
}

/// Puts what was counted over what is there. The rows come from a query named `counted`.
const TAKE_IN: &str = "INSERT INTO whatsapp.template_days AS d
        (template, language, day, sent, delivered, read, replied, tapped, blocked, cost, currency,
         added_to_cart, purchases, sales)
    SELECT * FROM counted ON CONFLICT (template, language, day) DO UPDATE SET
        sent = greatest(d.sent, EXCLUDED.sent),
        delivered = greatest(d.delivered, EXCLUDED.delivered),
        read = greatest(d.read, EXCLUDED.read),
        replied = greatest(d.replied, EXCLUDED.replied),
        tapped = greatest(d.tapped, EXCLUDED.tapped),
        cost = greatest(d.cost, EXCLUDED.cost),
        currency = coalesce(EXCLUDED.currency, d.currency),
        added_to_cart = greatest(d.added_to_cart, EXCLUDED.added_to_cart),
        purchases = greatest(d.purchases, EXCLUDED.purchases),
        sales = greatest(d.sales, EXCLUDED.sales)
    WHERE EXCLUDED.sent > d.sent OR EXCLUDED.delivered > d.delivered OR EXCLUDED.read > d.read
        OR EXCLUDED.replied > d.replied OR EXCLUDED.tapped > d.tapped OR EXCLUDED.cost > d.cost
        OR EXCLUDED.added_to_cart > d.added_to_cart OR EXCLUDED.purchases > d.purchases
        OR EXCLUDED.sales > d.sales OR d.currency IS NULL AND EXCLUDED.currency IS NOT NULL";

/// Brings the sums on the templates up to their days. Of what Meta counted only the day is
/// known, and its middle is the same day almost everywhere.
const ADD_UP: &str = "UPDATE whatsapp.templates t SET
        sent = greatest(t.sent, s.sent), delivered = greatest(t.delivered, s.delivered),
        read = greatest(t.read, s.read), tapped = greatest(t.tapped, s.tapped),
        used_at = CASE WHEN s.last IS NULL OR s.last <= (t.used_at AT TIME ZONE 'UTC')::date
            THEN t.used_at ELSE least(now(), (s.last + time '12:00') AT TIME ZONE 'UTC') END
    FROM (SELECT template, language, sum(sent) AS sent, sum(delivered) AS delivered,
                 sum(read) AS read, sum(tapped) AS tapped, max(day) FILTER (WHERE sent > 0) AS last
            FROM whatsapp.template_days GROUP BY template, language) s
    WHERE t.name = s.template AND t.language = s.language
      AND (s.sent > t.sent OR s.delivered > t.delivered OR s.read > t.read
           OR s.tapped > t.tapped OR s.last > coalesce((t.used_at AT TIME ZONE 'UTC')::date, '-infinity'))";

async fn add_up(conn: &mut PgConnection) -> anyhow::Result<()> {
    let added = sqlx::query(ADD_UP).execute(conn).await;
    added.context("add up the days of the templates").map(drop)
}

impl Database {
    /// Counts the messages that went out with a template since a moment, and the answers to
    /// them. Gives whether anything is new.
    pub fn whatsapp_count_templates(
        &self,
        since: i64,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let used = sqlx::query(
                    "UPDATE whatsapp.templates t SET used_at = m.at
                       FROM (SELECT template, language, max(at) AS at FROM whatsapp.messages
                              WHERE template IS NOT NULL AND NOT from_customer
                                AND at >= to_timestamp($1)
                                AND state IN ('accepted', 'delivered', 'read')
                              GROUP BY template, language) m
                      WHERE t.name = m.template AND t.language = m.language
                        AND (t.used_at IS NULL OR t.used_at < m.at)",
                );
                let used = used.bind(since).execute(&mut *conn).await;
                let used = used.context("note when the templates were used")?;
                let sql = format!(
                    "WITH sent AS (
                        SELECT m.template, m.language, (m.at AT TIME ZONE 'UTC')::date AS day,
                               m.state, a.replied, a.tapped
                          FROM whatsapp.messages m
                          JOIN whatsapp.templates t
                            ON t.name = m.template AND t.language = m.language
                          LEFT JOIN LATERAL (
                               SELECT true AS replied,
                                      bool_or(a.kind IN ('answer', 'flow_answer')) AS tapped
                                 FROM whatsapp.messages a
                                WHERE a.chat = m.chat AND a.at >= m.at AND a.answers = m.id
                                  AND a.from_customer
                               HAVING count(*) > 0) a ON true
                         WHERE m.template IS NOT NULL AND NOT m.from_customer
                           AND m.at >= date_trunc('day', to_timestamp($1), 'UTC')
                           AND m.state IN ('accepted', 'delivered', 'read')),
                     counted AS (
                        SELECT template, language, day, count(*)::int,
                               (count(*) FILTER (WHERE state <> 'accepted'))::int,
                               (count(*) FILTER (WHERE state = 'read'))::int,
                               count(replied)::int, (count(*) FILTER (WHERE tapped))::int,
                               0, 0::numeric, NULL::text, 0, 0, 0::numeric
                          FROM sent GROUP BY template, language, day)
                     {TAKE_IN}"
                );
                let new = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(since);
                let new = new.execute(&mut *conn).await;
                let new = new.context("count the messages of the templates")?;
                if new.rows_affected() > 0 {
                    add_up(&mut *conn).await?;
                }
                Ok(new.rows_affected() + used.rows_affected() > 0)
            })
            .await
        })
    }

    /// Takes in the days that Meta counted. Gives whether anything is new.
    pub fn whatsapp_template_days_came(
        &self,
        days: Vec<WhatsAppTemplateDay>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            fn all<T>(
                days: &[WhatsAppTemplateDay],
                pick: impl Fn(&WhatsAppTemplateDay) -> T,
            ) -> Vec<T> {
                days.iter().map(pick).collect()
            }
            write(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "WITH counted AS (
                        SELECT n.template, n.language, n.day::date, n.sent, n.delivered, n.read,
                               0, n.tapped, 0, n.cost / 10000.0, n.currency,
                               n.added_to_cart, n.purchases, n.sales / 10000.0
                          FROM unnest($1::text[], $2::text[], $3::text[], $4::int[], $5::int[],
                                      $6::int[], $7::int[], $8::bigint[], $9::text[],
                                      $10::int[], $11::int[], $12::bigint[])
                               AS n(template, language, day, sent, delivered, read, tapped, cost,
                                    currency, added_to_cart, purchases, sales)
                          JOIN whatsapp.templates t
                            ON t.name = n.template AND t.language = n.language)
                     {TAKE_IN}"
                );
                let new = sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(all(&days, |day| day.template.clone()))
                    .bind(all(&days, |day| day.language.clone()))
                    .bind(all(&days, |day| day.day.clone()))
                    .bind(all(&days, |day| day.sent))
                    .bind(all(&days, |day| day.delivered))
                    .bind(all(&days, |day| day.read))
                    .bind(all(&days, |day| day.tapped))
                    .bind(all(&days, |day| day.cost))
                    .bind(all(&days, |day| day.currency.clone()))
                    .bind(all(&days, |day| day.added_to_cart))
                    .bind(all(&days, |day| day.purchases))
                    .bind(all(&days, |day| day.sales))
                    .execute(&mut *conn)
                    .await
                    .context("take in the days that Meta counted")?;
                if new.rows_affected() > 0 {
                    add_up(&mut *conn).await?;
                }
                Ok(new.rows_affected() > 0)
            })
            .await
        })
    }

    /// The offers that people got since a moment, the newest first.
    pub fn whatsapp_offers_used(
        &self,
        since: i64,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppTemplateAtMeta>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let offers = sqlx::query_as::<_, AtMeta>(
                    "SELECT meta_id, name, language, category FROM whatsapp.templates t
                      WHERE meta_id IS NOT NULL AND category = 'Marketing' AND EXISTS (
                            SELECT 1 FROM whatsapp.template_days d
                             WHERE d.template = t.name AND d.language = t.language
                               AND d.delivered > 0 AND d.day >= to_timestamp($1)::date)
                      ORDER BY used_at DESC NULLS LAST, name, language",
                );
                let offers = offers.bind(since).fetch_all(conn).await;
                let offers = offers.context("read the offers that were used")?;
                Ok(offers.into_iter().map(Into::into).collect())
            })
            .await
        })
    }

    /// The templates that can have been sent, the last used first, and the last day that Meta
    /// counted, in seconds. Only its days have a currency.
    pub fn whatsapp_templates_to_count(
        &self,
    ) -> impl Future<Output = anyhow::Result<(Vec<WhatsAppTemplateAtMeta>, Option<i64>)>> + Send + 'static
    {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let templates: Vec<AtMeta> = sqlx::query_as(
                    "SELECT meta_id, name, language, category FROM whatsapp.templates
                      WHERE meta_id IS NOT NULL AND state IN ('active', 'paused', 'in review')
                      ORDER BY used_at DESC NULLS LAST, edited_at DESC, name, language
                      LIMIT 1000",
                )
                .fetch_all(&mut *conn)
                .await
                .context("read the templates to count")?;
                let last = sqlx::query_scalar(
                    "SELECT extract(epoch FROM max(day))::bigint FROM whatsapp.template_days \
                      WHERE currency IS NOT NULL",
                )
                .fetch_one(&mut *conn)
                .await
                .context("read the last day of the templates")?;
                Ok((templates.into_iter().map(Into::into).collect(), last))
            })
            .await
        })
    }
}
