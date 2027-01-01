//! A campaign where Meta chooses who of its people gets it, and when.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::campaigns::WhatsAppCampaign;
use super::kept::select;
use super::{StoredObject, WhatsAppBy, WhatsAppRow, read, write};
use crate::Database;

/// Somebody whom Meta may choose. It has no `Debug`, so that nobody's phone number is printed by
/// accident.
#[derive(Clone)]
pub struct WhatsAppChoice {
    pub place: i32,
    pub phone: String,
    /// What their message says, by the names of its variables.
    pub values: StoredObject,
}

/// Who of a campaign `p` doesn't want it any more, in a chat `c`.
const WANTS_NONE: &str = "c.phone = p.phone AND (c.offers_stopped_at IS NOT NULL \
     OR c.number = p.number AND c.blocked_at IS NOT NULL)";

impl Database {
    /// The campaigns that Meta has, or that are on their way to it. Also the ones that ended a
    /// few days ago, because people still read, tap and buy.
    pub fn whatsapp_campaigns_at_meta(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppCampaign>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.campaigns t \
                      WHERE t.meta_chooses IS NOT NULL \
                        AND (t.state IN ('in review', 'sending') \
                             OR t.meta_id IS NOT NULL AND t.state NOT IN ('draft', 'finished') \
                             OR t.meta_id IS NOT NULL AND t.ended_at > now() - interval '7 days') \
                      ORDER BY t.name",
                    select("t", WhatsAppCampaign::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(conn)
                    .await
                    .context("read the campaigns that Meta has")
            })
            .await
        })
    }

    /// The next people of a campaign whom Meta may choose, after the one with this place. Also
    /// the ones who got it, because Meta stops when its list is too short.
    pub fn whatsapp_choices(
        &self,
        campaign: &str,
        after: i32,
        count: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppChoice>>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT p.place, p.phone, p.values FROM whatsapp.campaign_people p \
                      WHERE p.campaign = $1 AND p.state <> 'left out' AND p.phone IS NOT NULL \
                        AND p.place > $2 \
                        AND NOT EXISTS (SELECT 1 FROM whatsapp.chats c WHERE {WANTS_NONE}) \
                      ORDER BY p.place LIMIT $3"
                );
                let people: Vec<(i32, String, StoredObject)> = sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&campaign)
                    .bind(after)
                    .bind(i64::from(count))
                    .fetch_all(conn)
                    .await
                    .context("read whom Meta may choose")?;
                let people = people
                    .into_iter()
                    .map(|(place, phone, values)| WhatsAppChoice {
                        place,
                        phone,
                        values,
                    });
                Ok(people.collect())
            })
            .await
        })
    }

    /// The phone numbers of those in a campaign who don't want it any more. Also the ones who got
    /// it, because Meta doesn't say that it writes to nobody twice.
    pub fn whatsapp_choices_gone(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT p.phone FROM whatsapp.campaign_people p \
                      WHERE p.campaign = $1 AND p.state <> 'left out' AND p.phone IS NOT NULL \
                        AND EXISTS (SELECT 1 FROM whatsapp.chats c WHERE {WANTS_NONE})"
                );
                sqlx::query_scalar(AssertSqlSafe(sql))
                    .bind(&campaign)
                    .fetch_all(conn)
                    .await
                    .context("find who doesn't want a campaign any more")
            })
            .await
        })
    }

    /// Leaves these people of a campaign out, now that Meta can't choose them any more.
    pub fn whatsapp_leave_out_choices(
        &self,
        campaign: &str,
        phones: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "UPDATE whatsapp.campaign_people p \
                        SET state = 'left out', reason = CASE WHEN EXISTS ( \
                                SELECT 1 FROM whatsapp.chats c \
                                 WHERE {WANTS_NONE} AND c.offers_stopped_at IS NOT NULL) \
                            THEN 'asked_to_stop' ELSE 'blocked' END \
                      WHERE p.campaign = $1 AND p.phone = ANY ($2) AND p.state = 'waiting' \
                        AND p.message IS NULL"
                );
                let left_out = sqlx::query(AssertSqlSafe(sql));
                let left_out = left_out.bind(&campaign).bind(&phones).execute(conn).await;
                left_out.context("leave people out whom Meta may choose")?;
                Ok(())
            })
            .await
        })
    }

    /// Forgets who was in a campaign, because it is a draft again.
    pub fn whatsapp_forget_choices(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query("DELETE FROM whatsapp.campaign_people WHERE campaign = $1")
                    .bind(&campaign)
                    .execute(conn)
                    .await
                    .context("forget who was in a campaign")?;
                Ok(())
            })
            .await
        })
    }
}
