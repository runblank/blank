//! Campaigns: one template to many people, and how far each of them got.

use anyhow::Context;
use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::kept;
use super::{StoredObject, WhatsAppBy, WhatsAppRow, read};
use crate::Database;

kept! {
    "whatsapp.campaigns",
    "name = {}",
    "name state template number list filters =people =left_out =sent =delivered =read =replied \
     =failed @goes_out_at $cost why meta_id language currency values by_hand meta_chooses \
     tapped made_by !edited_at !state_at @started_at @ended_at website list_id login started_by \
     by_agent $highest_price @planned_at",
    /// One campaign. Its figures follow from its people. Moments are seconds since 1970
    /// (UTC).
    #[derive(Debug)]
    pub struct WhatsAppCampaign {
        pub name: String,
        /// `draft`, `in review`, `rejected`, `scheduled`, `sending`, `held`, `paused`,
        /// `stopped` or `finished`.
        pub state: String,
        pub template: Option<String>,
        pub number: String,
        /// The owner's own list the people come from, and what narrows it.
        pub list: Option<String>,
        pub filters: StoredObject,
        pub people: i32,
        pub left_out: i32,
        pub sent: i32,
        pub delivered: i32,
        pub read: i32,
        pub replied: i32,
        pub failed: i32,
        pub goes_out_at: Option<i64>,
        /// In ten-thousandths of the currency.
        pub cost: i64,
        pub why: Option<String>,
        pub meta_id: Option<String>,
        pub language: Option<String>,
        pub currency: Option<String>,
        /// Where the value of each variable comes from.
        pub values: StoredObject,
        /// People ticked or unticked by hand.
        pub by_hand: StoredObject,
        /// Set when Meta chooses who gets it.
        pub meta_chooses: Option<StoredObject>,
        pub tapped: i32,
        pub made_by: Option<String>,
        pub edited_at: i64,
        pub state_at: i64,
        pub started_at: Option<i64>,
        pub ended_at: Option<i64>,
        /// What people did on the website.
        pub website: Option<StoredObject>,
        /// The id of the list, which stays when the list gets another name.
        pub list_id: Option<String>,
        /// The login and the name of who started it, and whether an agent did it for them.
        pub login: Option<String>,
        pub started_by: Option<String>,
        pub by_agent: bool,
        /// The most one delivery may cost, in ten-thousandths of the currency.
        pub highest_price: Option<i64>,
        /// When somebody means to send a draft.
        pub planned_at: Option<i64>,
    }
}

/// Which campaigns a list is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhatsAppCampaigns {
    /// Every campaign, also drafts.
    #[default]
    All,
    Scheduled,
    /// The ones that have begun, whether or not they came to their end.
    Sent,
    Drafts,
}

/// Campaigns by their `goes_out_at`, the newest first and drafts before them.
impl WhatsAppListed for WhatsAppCampaign {
    type Of = WhatsAppCampaigns;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.campaigns t",
        row: WhatsAppCampaign::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("state", "t.state"),
            ("template", "t.template"),
            ("number", "t.number"),
            ("list", "t.list"),
            ("#people", "t.people"),
            ("#sent", "t.sent"),
            ("#delivered", "t.delivered"),
            ("#read", "t.read"),
            ("#replied", "t.replied"),
            ("#failed", "t.failed"),
            ("@goes_out_at", "t.goes_out_at"),
            ("@edited_at", "t.edited_at"),
        ],
        words: "t.name, t.template, replace(t.template, '_', ' ')",
        order: "t.goes_out_at DESC NULLS FIRST, t.name",
    };

    fn only(of: &WhatsAppCampaigns, sql: &mut QueryBuilder<Postgres>) {
        sql.push(match of {
            WhatsAppCampaigns::All => "true",
            WhatsAppCampaigns::Scheduled => "t.state = 'scheduled'",
            WhatsAppCampaigns::Sent => "t.state NOT IN ('scheduled', 'draft')",
            WhatsAppCampaigns::Drafts => "t.state = 'draft'",
        });
    }
}

kept! {
    "whatsapp.campaign_people",
    "campaign = {} AND place = {}::text::int",
    "campaign place number person phone row values state reason why ~goes_out_on chat message \
     @sent_at @delivered_at @read_at @replied_at @failed_at @try_again_at @taken_at",
    /// One person of a campaign. It has no `Debug`, so that nobody's name or phone number is
    /// printed by accident.
    pub struct WhatsAppCampaignPerson {
        pub campaign: String,
        /// Their place in the audience.
        pub place: i32,
        pub number: String,
        pub person: String,
        pub phone: Option<String>,
        /// The key of their row in the owner's list, and the values of their message.
        pub row: Option<super::Stored<serde_json::Value>>,
        pub values: StoredObject,
        /// `waiting`, `left out`, `accepted`, `held`, `delivered`, `read` or `failed`.
        pub state: String,
        /// Why they are left out or it failed: in one word to count by, and in words.
        pub reason: Option<String>,
        pub why: Option<String>,
        /// The day it goes out when it takes several, as `YYYY-MM-DD`.
        pub goes_out_on: Option<String>,
        pub chat: Option<String>,
        pub message: Option<String>,
        pub sent_at: Option<i64>,
        pub delivered_at: Option<i64>,
        pub read_at: Option<i64>,
        pub replied_at: Option<i64>,
        pub failed_at: Option<i64>,
        pub try_again_at: Option<i64>,
        /// When it was their turn.
        pub taken_at: Option<i64>,
    }
}

/// People of the campaign with this name, in the order of its audience.
impl WhatsAppListed for WhatsAppCampaignPerson {
    type Of = String;
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.campaign_people t",
        row: WhatsAppCampaignPerson::COLUMNS,
        besides: "",
        columns: &[
            ("person", "t.person"),
            ("phone", "t.phone"),
            ("state", "t.state"),
            ("reason", "t.reason"),
            ("@sent_at", "t.sent_at"),
            ("@goes_out_on", "t.goes_out_on"),
            ("@try_again_at", "t.try_again_at"),
        ],
        words: "t.person, t.phone",
        order: "t.place",
    };

    fn only(campaign: &String, sql: &mut QueryBuilder<Postgres>) {
        sql.push("t.campaign = ").push_bind(campaign.clone());
    }
}

impl Database {
    /// Why messages of a campaign didn't arrive or people were left out: the state, the
    /// reason in one word and how many people, the most frequent first.
    pub fn whatsapp_campaign_reasons(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<(String, Option<String>, i64)>>> + Send + 'static
    {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_as(
                    "SELECT state, reason, count(*) FROM whatsapp.campaign_people \
                      WHERE campaign = $1 AND state IN ('left out', 'failed', 'held') \
                      GROUP BY state, reason ORDER BY 3 DESC, 1, 2",
                )
                .bind(&campaign)
                .fetch_all(&mut *conn)
                .await
                .context("count why people of a campaign got nothing")
            })
            .await
        })
    }

    /// How many of the people whom a campaign missed for this reason can get it again, and from
    /// when the first of them can.
    pub fn whatsapp_campaign_again(
        &self,
        campaign: &str,
        reason: &str,
    ) -> impl Future<Output = anyhow::Result<(i64, Option<i64>)>> + Send + 'static {
        let (db, campaign, reason) = (self.clone(), campaign.to_string(), reason.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_as(
                    "SELECT count(*), extract(epoch FROM min(try_again_at))::bigint \
                       FROM whatsapp.campaign_people \
                      WHERE campaign = $1 AND reason = $2 AND try_again_at IS NOT NULL",
                )
                .bind(&campaign)
                .bind(&reason)
                .fetch_one(&mut *conn)
                .await
                .context("count who can get a campaign again")
            })
            .await
        })
    }

    /// The message of the first person who got one from a campaign.
    pub fn whatsapp_campaign_first(
        &self,
        campaign: &str,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let (db, campaign) = (self.clone(), campaign.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_scalar(
                    "SELECT message FROM whatsapp.campaign_people \
                      WHERE campaign = $1 AND message IS NOT NULL ORDER BY place LIMIT 1",
                )
                .bind(&campaign)
                .fetch_optional(&mut *conn)
                .await
                .context("find the first message of a campaign")
            })
            .await
        })
    }
}
