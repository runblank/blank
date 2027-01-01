//! A campaign where Meta chooses who of its people gets it, and when. Meta sends by itself and
//! tells of each message only afterwards, and then it is written here.

use std::collections::HashMap;

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::campaigns::WhatsAppCampaign;
use super::going_out::{WhatsAppTurn, chats_with, note_taken, turns_of};
use super::kept::{add_many, select};
use super::{StoredObject, WhatsAppBy, WhatsAppMessage, WhatsAppRow, read, write};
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

/// A message that Meta sent by itself. It has no `Debug` either.
#[derive(Clone)]
pub struct WhatsAppSentByMeta {
    /// Meta's id of it.
    pub meta_id: String,
    pub phone: String,
    /// In seconds since 1970 (UTC).
    pub at: i64,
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

    /// The ones of these messages that aren't here yet.
    pub fn whatsapp_not_written(
        &self,
        sent: Vec<WhatsAppSentByMeta>,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppSentByMeta>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let ids: Vec<&str> = sent.iter().map(|sent| sent.meta_id.as_str()).collect();
                let here: Vec<String> = sqlx::query_scalar(
                    "SELECT meta_id FROM whatsapp.messages WHERE meta_id = ANY ($1)",
                )
                .bind(ids)
                .fetch_all(conn)
                .await
                .context("find the messages that are here")?;
                let new = |sent: &WhatsAppSentByMeta| !here.contains(&sent.meta_id);
                Ok(sent.into_iter().filter(new).collect())
            })
            .await
        })
    }

    /// Writes the messages that Meta sent to people of a campaign by itself. Those that are known
    /// stay as they are. `write_one` writes the message of one person, or nothing when it can't be
    /// filled in. Gives how many are new.
    pub fn whatsapp_were_chosen(
        &self,
        campaign: &str,
        number: &str,
        sent: Vec<WhatsAppSentByMeta>,
        mut write_one: impl FnMut(&WhatsAppTurn) -> Option<WhatsAppMessage> + Send + 'static,
    ) -> impl Future<Output = anyhow::Result<usize>> + Send + 'static {
        let db = self.clone();
        let (campaign, number) = (campaign.to_string(), number.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let mut sent: HashMap<&str, &WhatsAppSentByMeta> = sent
                    .iter()
                    .map(|sent| (sent.phone.as_str(), sent))
                    .collect();
                let phones: Vec<&str> = sent.keys().copied().collect();
                let mut people = Vec::new();
                for turn in turns_of(&mut *conn, &campaign, &phones).await? {
                    // A message went to one person, so it belongs to one row.
                    let Some(sent) = sent.remove(turn.phone.as_str()) else {
                        continue;
                    };
                    if let Some(message) = write_one(&turn) {
                        let message = WhatsAppMessage {
                            meta_id: Some(sent.meta_id.clone()),
                            at: sent.at,
                            ..message
                        };
                        people.push((turn, message));
                    }
                }
                let chats = chats_with(&mut *conn, &number, &people).await?;
                let (mut places, mut messages) = (Vec::new(), Vec::new());
                for (turn, mut message) in people {
                    if let Some(chat) = chats.get(&turn.phone) {
                        message.chat.clone_from(chat);
                        places.push(turn.place);
                        messages.push(message);
                    }
                }
                let added = add_many(&mut *conn, &messages, false).await?;
                let taken: Vec<_> = places
                    .into_iter()
                    .zip(added)
                    .map(|(place, message)| (place, message.chat, message.id))
                    .collect();
                note_taken(&mut *conn, &campaign, &taken).await?;
                // Only what moves is counted, and nothing here is left to be sent.
                let messages: Vec<&str> = taken.iter().map(|(.., id)| id.as_str()).collect();
                sqlx::query("UPDATE whatsapp.messages SET state = 'accepted' WHERE id = ANY ($1)")
                    .bind(messages)
                    .execute(conn)
                    .await
                    .context("say that Meta sent the messages of a campaign")?;
                Ok(taken.len())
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
