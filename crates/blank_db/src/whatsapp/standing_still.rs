//! A campaign stands still, goes on, and ends.

use anyhow::Context;
use sqlx::AssertSqlSafe;
use sqlx::postgres::PgConnection;

use super::campaigns::WhatsAppCampaign;
use super::going_out::hold;
use super::kept::select;
use super::{WhatsAppBy, WhatsAppRow, read, write};
use crate::Database;

/// The reasons for which Meta takes no more of a whole campaign.
pub(super) const HALTS: &str =
    "('template_paused', 'template_disabled', 'no_money', 'locked', 'too_many_people')";

/// Takes back what Meta hasn't got. Whoever it was for waits for their turn again, and so do the
/// ones Meta refused only because it took no more of the whole campaign.
async fn take_back(conn: &mut PgConnection, campaign: &str) -> anyhow::Result<()> {
    // Whoever hands one over right now is waited for, and then it stays.
    let mut back: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM whatsapp.messages \
          WHERE campaign = $1 AND state = 'sending' AND handed_at IS NULL \
          ORDER BY id FOR UPDATE",
    )
    .bind(campaign)
    .fetch_all(&mut *conn)
    .await
    .context("find the messages of a campaign that Meta hasn't got")?;
    let sql = format!(
        "UPDATE whatsapp.campaign_people p \
            SET state = 'waiting', reason = NULL, why = NULL, taken_at = NULL, sent_at = NULL, \
                failed_at = NULL, try_again_at = NULL, message = NULL \
           FROM (SELECT place, message FROM whatsapp.campaign_people \
                  WHERE campaign = $1 AND (message = ANY ($2) OR reason IN {HALTS})) back \
          WHERE p.campaign = $1 AND p.place = back.place RETURNING back.message"
    );
    let refused: Vec<Option<String>> = sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(campaign)
        .bind(&back)
        .fetch_all(&mut *conn)
        .await
        .context("let people of a campaign wait again")?;
    back.extend(refused.into_iter().flatten());
    if back.is_empty() {
        return Ok(());
    }
    // A chat that only has messages of campaigns shows its newest one.
    sqlx::query(
        "WITH gone AS (DELETE FROM whatsapp.messages WHERE id = ANY ($1) RETURNING id, chat) \
         UPDATE whatsapp.chats c SET last_message = \
                (SELECT m.id FROM whatsapp.messages m WHERE m.chat = c.id AND m.id <> ALL ($1) \
                  ORDER BY m.at DESC, m.place DESC LIMIT 1) \
           FROM gone WHERE c.id = gone.chat AND c.last_message = gone.id",
    )
    .bind(&back)
    .execute(conn)
    .await
    .context("take back messages of a campaign")?;
    Ok(())
}

/// How a campaign stands that goes out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppGoing {
    /// How many wait for their turn.
    pub wait: i64,
    /// How many messages wait to be handed to Meta.
    pub queued: i64,
    /// How many were handed to Meta a moment ago, without an answer yet.
    pub handed: i64,
    /// How many Meta holds until it has seen how the first people react.
    pub held: i64,
    /// Why Meta takes no more of them, in the word of a person's reason.
    pub stops: Option<String>,
}

impl Database {
    /// How a campaign stands that goes out.
    pub fn whatsapp_going(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<WhatsAppGoing>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT (SELECT count(*) FROM whatsapp.campaign_people \
                              WHERE campaign = $1 AND state = 'waiting' AND taken_at IS NULL) \
                                AS wait, \
                            count(*) FILTER (WHERE m.state = 'sending' \
                                               AND m.handed_at IS NULL) AS queued, \
                            count(*) FILTER (WHERE m.state = 'sending' \
                                               AND m.handed_at > now() - interval '1 minute') \
                                AS handed, \
                            count(*) FILTER (WHERE m.state = 'held') AS held, \
                            (SELECT reason FROM whatsapp.campaign_people \
                              WHERE campaign = $1 AND reason IN {HALTS} LIMIT 1) AS stops \
                       FROM whatsapp.messages m \
                      WHERE m.campaign = $1 AND m.state IN ('sending', 'held')"
                );
                let (wait, queued, handed, held, stops) = sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&campaign)
                    .fetch_one(conn)
                    .await
                    .context("look how a campaign stands")?;
                Ok(WhatsAppGoing {
                    wait,
                    queued,
                    handed,
                    held,
                    stops,
                })
            })
            .await
        })
    }

    /// Makes a campaign stand still, and lets everybody wait who hasn't got it. Gives whether it
    /// went out until now.
    pub fn stop_whatsapp_campaign(
        &self,
        campaign: &str,
        why: Option<&str>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        let why = why.map(str::to_string);
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                hold(&mut *conn, &campaign).await?;
                let stopped = sqlx::query(
                    "UPDATE whatsapp.campaigns SET state = 'stopped', state_at = now(), why = $2 \
                      WHERE name = $1 AND state IN ('scheduled', 'sending', 'held', 'finished')",
                )
                .bind(&campaign)
                .bind(&why)
                .execute(&mut *conn)
                .await
                .context("make a campaign stand still")?;
                take_back(conn, &campaign).await?;
                Ok(stopped.rows_affected() > 0)
            })
            .await
        })
    }

    /// Lets everybody wait again whose message Meta didn't take because it was one too many.
    pub fn whatsapp_turns_back(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                hold(&mut *conn, &campaign).await?;
                take_back(conn, &campaign).await
            })
            .await
        })
    }

    /// Moves a campaign that goes out to another state, such as `finished`. Gives whether it
    /// stood in another one before.
    pub fn whatsapp_campaign_stands(
        &self,
        campaign: &str,
        state: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, campaign, state) = (self.clone(), campaign.to_string(), state.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let moved = sqlx::query(
                    "UPDATE whatsapp.campaigns \
                        SET state = $2, state_at = now(), \
                            ended_at = CASE WHEN $2 = 'finished' THEN now() END \
                      WHERE name = $1 AND state IN ('sending', 'held', 'finished') \
                        AND state <> $2",
                )
                .bind(&campaign)
                .bind(&state)
                .execute(conn)
                .await
                .context("say how a campaign stands")?;
                Ok(moved.rows_affected() > 0)
            })
            .await
        })
    }

    /// The campaigns that are due or on their way, and when the next one is due. Meta can take
    /// no more of one that seemed to be over, so those are among them too.
    pub fn whatsapp_campaigns_now(
        &self,
    ) -> impl Future<Output = anyhow::Result<(Vec<WhatsAppCampaign>, Option<i64>)>> + Send + 'static
    {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.campaigns t \
                      WHERE t.meta_chooses IS NULL \
                        AND (t.state IN ('sending', 'held') \
                             OR t.state = 'scheduled' AND t.goes_out_at <= now() \
                             OR t.state IN ('stopped', 'finished') \
                                AND EXISTS (SELECT 1 FROM whatsapp.campaign_people p \
                                             WHERE p.campaign = t.name AND p.reason IN {HALTS})) \
                      ORDER BY t.goes_out_at, t.name",
                    select("t", WhatsAppCampaign::COLUMNS)
                );
                let now = sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the campaigns that go out")?;
                let next = sqlx::query_scalar(
                    "SELECT floor(extract(epoch FROM min(goes_out_at)))::bigint \
                       FROM whatsapp.campaigns \
                      WHERE state = 'scheduled' AND goes_out_at > now() AND meta_chooses IS NULL",
                )
                .fetch_one(conn)
                .await
                .context("read when the next campaign is due")?;
                Ok((now, next))
            })
            .await
        })
    }
}
