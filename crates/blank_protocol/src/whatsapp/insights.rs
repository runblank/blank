//! What was sent, what it cost, and calls, for some time.

use blank_whatsapp::Money;
use serde::{Deserialize, Serialize};

/// Asks for the figures of some days, both included, as `YYYY-MM-DD`. Meta keeps them for
/// 12 months.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InsightsOf {
    pub from: String,
    pub to: String,
    /// Only one number.
    #[serde(default)]
    pub number: Option<String>,
    /// Only people of one country, as an ISO code of two letters.
    #[serde(default)]
    pub country: Option<String>,
}

/// The figures of some time.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Insights {
    pub total: Figures,
    /// Every day of the time, as `YYYY-MM-DD`, the oldest first.
    pub days: Vec<(String, Figures)>,
    /// Each number by its name.
    pub numbers: Vec<(String, Figures)>,
    /// The currency of every cost in them.
    pub currency: String,
    /// The countries there are figures for.
    pub countries: Vec<String>,
    /// The first day Meta still has.
    pub first_day: String,
    pub free: FreeReplies,
    /// What is left of the money added at Meta, when the business pays that way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balance: Option<Money>,
}

/// Counts and costs. A cost is a whole number of the smallest unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Figures {
    /// Templates and replies that were sent.
    pub templates: u64,
    pub sent_replies: u64,
    pub delivered: u64,
    pub received: u64,
    pub marketing: Charged,
    pub utility: Charged,
    pub authentication: Charged,
    pub replies: Charged,
    pub calls_in: u64,
    pub calls_out: u64,
    pub seconds_in: u64,
    pub seconds_out: u64,
    pub calls_cost: i64,
}

/// How many messages of one kind were free, how many were charged, and what they cost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charged {
    pub free: u64,
    pub charged: u64,
    pub cost: i64,
}

/// How many of the free replies of this month each number has used.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeReplies {
    /// The month, as `YYYY-MM`.
    pub month: String,
    pub of: u64,
    pub used: Vec<(String, u64)>,
}
