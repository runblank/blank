//! Meta's service for offers: its terms, what Meta may change, and the highest price.

use blank_whatsapp::OfferChanges;
use serde::{Deserialize, Serialize};

use super::TemplateOf;

/// How the business stands with Meta's service for offers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offers {
    /// When somebody accepted Meta's terms. Without them Meta sends no offers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_accepted_at: Option<i64>,
    /// What Meta may change by itself when a template says nothing else.
    pub changes: OfferChanges,
    /// Meta is told who read and tapped.
    pub shares_taps: bool,
    /// The website whose visits and purchases are counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    pub agreement: Agreement,
    /// Meta can choose who of an audience gets a campaign.
    pub meta_chooses: bool,
}

/// The agreement that Meta wants before a highest price can be set.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stands", rename_all = "snake_case")]
pub enum Agreement {
    #[default]
    None,
    /// Meta sent it, and it can be sent again from a time on.
    Waiting {
        name: String,
        email: String,
        sent_at: i64,
        again_at: i64,
    },
    Signed {
        name: String,
        at: i64,
    },
}

/// Who signs the agreement.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signer {
    pub name: String,
    pub email: String,
}

/// Counts what people do on the website after they tapped in an offer, or stops counting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountWebsite {
    pub on: bool,
}

/// Asks what Meta expects at different highest prices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PricesOf {
    #[serde(default)]
    pub template: Option<TemplateOf>,
    /// From how many days back: 1, 7, 14 or 28.
    pub days: u32,
}

/// What Meta expects at each price, the lowest first. Prices are whole numbers of the
/// smallest unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices {
    /// The country they are for, as an ISO code of two letters.
    pub country: String,
    pub currency: String,
    /// What Meta takes when there is no highest price.
    pub meta: i64,
    pub estimates: Vec<Estimate>,
}

/// What Meta expects at one highest price.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estimate {
    pub price: i64,
    /// How many of a thousand messages arrive, at least and at most.
    pub delivered: (u32, u32),
    /// What each of them costs, at least and at most.
    pub cost: (i64, i64),
}
