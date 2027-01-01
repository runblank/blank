//! Campaigns: one template for many people.

use blank_whatsapp::{Money, SentTemplate};
use serde::{Deserialize, Serialize};

use super::{AudienceOf, ListOf, Listed, Reason, TemplateOf, WhyNot};

/// Asks for a part of the list of campaigns.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignsOf {
    #[serde(default)]
    pub tab: CampaignTab,
    pub list: ListOf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignTab {
    /// Every campaign but drafts.
    #[default]
    All,
    Scheduled,
    Sent,
    Drafts,
}

/// One campaign as the list shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignLine {
    pub name: String,
    pub state: CampaignState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<TemplateOf>,
    /// The name of the owner's list its people come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
    pub number: String,
    pub people: u64,
    pub sent: u64,
    pub delivered: u64,
    pub read: u64,
    pub replied: u64,
    pub failed: u64,
    /// When it went out or goes out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// Meta chooses who gets it.
    #[serde(default)]
    pub by_meta: bool,
    /// Something keeps Meta from sending it at full speed.
    #[serde(default)]
    pub is_slow: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CampaignState {
    Draft,
    Scheduled,
    Sending,
    /// Meta holds the rest back while it sees how the first people react.
    Held,
    /// It can't go on, and why stands beside it.
    Stopped,
    /// Somebody paused it.
    Paused,
    Finished,
    /// Meta looks at a campaign where it chooses the people, and may say no.
    InReview,
    Rejected,
}

/// One campaign with everything that is known about it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Campaign {
    pub line: CampaignLine,
    /// Who it is for and what it says, as it was saved. Its list is empty while nobody is
    /// chosen, and all of it is missing when the list isn't there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<Box<AudienceOf>>,
    /// Since when it stands like this.
    pub state_at: i64,
    /// When somebody means to send a draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_at: Option<i64>,
    /// Why it is stopped, slow or rejected: Meta's own name for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How its message looks for the first person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Box<SentTemplate>>,
    /// How many taps its buttons got.
    pub tapped: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<Money>,
    /// Why messages didn't arrive, the most frequent first.
    pub not_delivered: Vec<Reason>,
    /// What people did on the website, when it is connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<OnWebsite>,
    /// Set when Meta chooses who gets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_chooses: Option<MetaChooses>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnWebsite {
    pub added_to_cart: u64,
    pub purchases: u64,
    pub sales: Money,
}

/// A campaign where Meta chooses who of the audience gets it, and when.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaChooses {
    pub looks_for: LooksFor,
    pub budget: Money,
    pub each_day: bool,
    pub spent: Money,
    pub starts: i64,
    /// Missing when it goes on until somebody ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<i64>,
    /// The earlier campaign whose people don't get this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave_out: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LooksFor {
    MostDeliveries,
    MostLinkTaps,
}

/// Asks for the people of a campaign whose message stopped for one reason.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPeopleOf {
    pub campaign: String,
    pub why: WhyNot,
    pub list: ListOf,
}

/// People of a campaign.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPeople {
    pub people: Listed<CampaignPerson>,
    /// How many of all of them can get it again, and from when.
    pub can_get_again: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again_at: Option<i64>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPerson {
    pub chat: String,
    /// The message they got or should have got, to open the chat where it stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub sent_again: bool,
}
