//! What a campaign brought of the things Meta only counts for its template: the taps, the cost,
//! and what people did on the website.

use anyhow::Context;

use super::{WhatsAppBy, read};
use crate::Database;

/// What Meta counted for one campaign. Sums are in ten-thousandths of the currency.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppCampaignCounted {
    pub campaign: String,
    /// Whether its template is an offer.
    pub offer: bool,
    pub tapped: i32,
    /// Missing as long as Meta hasn't said for every day what it charged.
    pub cost: Option<i64>,
    pub currency: Option<String>,
    pub added_to_cart: i32,
    pub purchases: i32,
    pub sales: i64,
}

/// The same as Postgres gives it.
type Counted = (
    String,
    bool,
    i32,
    Option<i64>,
    Option<String>,
    i32,
    i32,
    i64,
);

impl From<Counted> for WhatsAppCampaignCounted {
    fn from(row: Counted) -> Self {
        let (campaign, offer, tapped, cost, currency, added_to_cart, purchases, sales) = row;
        WhatsAppCampaignCounted {
            campaign,
            offer,
            tapped,
            cost,
            currency,
            added_to_cart,
            purchases,
            sales,
        }
    }
}

impl Database {
    /// What the campaigns that began since a moment brought. A campaign has the days of its
    /// template until the next one with the same template begins, and of these its share when the
    /// template was also sent otherwise. The ones where Meta chooses have a template of their own.
    pub fn whatsapp_campaigns_counted(
        &self,
        since: i64,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppCampaignCounted>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let counted = sqlx::query_as::<_, Counted>(
                    "WITH began AS (
                        SELECT name, template, language, sent,
                               (started_at AT TIME ZONE 'UTC')::date AS first,
                               (lead(started_at) OVER (PARTITION BY template, language
                                    ORDER BY started_at) AT TIME ZONE 'UTC')::date AS next
                          FROM whatsapp.campaigns
                         WHERE started_at >= to_timestamp($1) AND sent > 0
                           AND meta_chooses IS NULL),
                     days AS (
                        SELECT b.name, EXISTS (
                                   SELECT 1 FROM whatsapp.templates t
                                    WHERE t.name = b.template AND t.language = b.language
                                      AND t.category = 'Marketing') AS offer,
                               least(1, max(b.sent)::numeric / sum(d.sent)) AS share,
                               sum(d.tapped) AS tapped, sum(d.cost) AS cost,
                               bool_and(d.currency IS NOT NULL) AS charged,
                               max(d.currency) AS currency, sum(d.added_to_cart) AS added_to_cart,
                               sum(d.purchases) AS purchases, sum(d.sales) AS sales
                          FROM began b
                          JOIN whatsapp.template_days d
                            ON d.template = b.template AND d.language = b.language
                           AND d.day >= b.first
                           AND (b.next IS NULL OR d.day < greatest(b.next, b.first + 1))
                         GROUP BY b.name, b.template, b.language HAVING sum(d.sent) > 0)
                     SELECT name AS campaign, offer, round(tapped * share)::int AS tapped,
                            CASE WHEN charged THEN round(cost * share * 10000)::bigint END AS cost,
                            currency, round(added_to_cart * share)::int AS added_to_cart,
                            round(purchases * share)::int AS purchases,
                            round(sales * share * 10000)::bigint AS sales
                       FROM days",
                );
                let counted = counted.bind(since).fetch_all(conn).await;
                let counted = counted.context("count what the campaigns brought")?;
                Ok(counted.into_iter().map(Into::into).collect())
            })
            .await
        })
    }
}
