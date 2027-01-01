//! Campaigns: one template to many people.

use sqlx::QueryBuilder;
use sqlx::postgres::Postgres;

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::kept;
use super::{StoredObject, WhatsAppRow};

kept! {
    "whatsapp.campaigns",
    "name = {}",
    "name state template number list filters =people =left_out =sent =delivered =read =replied \
     =failed @goes_out_at $cost why meta_id language currency values by_hand meta_chooses \
     tapped made_by !edited_at !state_at @started_at @ended_at website",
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
