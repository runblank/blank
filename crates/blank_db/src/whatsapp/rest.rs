//! Who could still get a campaign that didn't reach them.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::standing_still::HALTS;
use super::{Stored, WhatsAppBy, read, write};
use crate::Database;

/// Whom a campaign didn't reach that could still get it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppRest {
    /// How many never had their turn.
    pub wait: i64,
    /// How many Meta held back that can be tried again now, and when the others can.
    pub again: i64,
    pub again_at: Option<i64>,
    /// The first digits of their phone numbers, each with how many of them never had their turn
    /// and how many can be tried again now.
    pub phones: Vec<(String, u64, u64)>,
}

impl Database {
    /// Whom a campaign didn't reach.
    pub fn whatsapp_rest(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<WhatsAppRest>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let sql = format!(
                    "WITH left_over AS ( \
                         SELECT left(p.phone, 5) AS phone, p.try_again_at, \
                                p.state = 'waiting' OR p.reason IN {HALTS} AS waits, \
                                p.reason = 'held_back' AND p.try_again_at <= now() AS again \
                           FROM whatsapp.campaign_people p \
                          WHERE p.campaign = $1 \
                            AND (p.state = 'waiting' OR p.reason IN {HALTS} \
                                 OR p.state = 'failed' AND p.reason = 'held_back' \
                                    AND p.try_again_at IS NOT NULL)) \
                     SELECT count(*) FILTER (WHERE waits) AS wait, \
                            count(*) FILTER (WHERE again) AS again, \
                            floor(extract(epoch FROM min(try_again_at) \
                                                     FILTER (WHERE NOT waits AND NOT again))) \
                                ::bigint AS again_at, \
                            (SELECT coalesce(jsonb_agg(jsonb_build_array(phone, wait, again)), \
                                             '[]') \
                               FROM (SELECT phone, count(*) FILTER (WHERE waits) AS wait, \
                                            count(*) FILTER (WHERE again) AS again \
                                       FROM left_over WHERE waits OR again GROUP BY phone) p) \
                                AS phones \
                       FROM left_over"
                );
                let (wait, again, again_at, Stored(phones)) = sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&campaign)
                    .fetch_one(conn)
                    .await
                    .context("count whom a campaign didn't reach")?;
                Ok(WhatsAppRest {
                    wait,
                    again,
                    again_at,
                    phones,
                })
            })
            .await
        })
    }

    /// Lets the ones get it again that Meta held back, as far as it may be tried again now.
    pub fn whatsapp_held_back_again(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "UPDATE whatsapp.campaign_people \
                        SET state = 'waiting', why = NULL, taken_at = NULL, \
                            sent_at = NULL, failed_at = NULL, try_again_at = NULL \
                      WHERE campaign = $1 AND state = 'failed' AND reason = 'held_back' \
                        AND try_again_at <= now()",
                )
                .bind(&campaign)
                .execute(conn)
                .await
                .context("let people get a campaign again")?;
                Ok(())
            })
            .await
        })
    }

    /// Keeps how many people a campaign would go to and what it costs about, in
    /// ten-thousandths of the currency, until it begins.
    pub fn whatsapp_campaign_reaches(
        &self,
        campaign: &str,
        (people, left_out): (u64, u64),
        cost: i64,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        let whole = |count: u64| i32::try_from(count).unwrap_or(i32::MAX);
        let (people, left_out) = (whole(people), whole(left_out));
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "UPDATE whatsapp.campaigns \
                        SET people = $2, left_out = $3, cost = $4 / 10000.0 \
                      WHERE name = $1 AND state IN ('draft', 'scheduled')",
                )
                .bind(&campaign)
                .bind(people)
                .bind(left_out)
                .bind(cost)
                .execute(conn)
                .await
                .context("keep whom a campaign would go to")?;
                Ok(())
            })
            .await
        })
    }
}
