//! What can be done with campaigns, and what Meta may do with offers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Money;

use super::{Stands, library};

/// Saves a draft of one template to many people.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveCampaign {
    pub name: String,
    pub template: String,
    /// The name of the number it goes out from.
    pub from: String,
    pub audience: CampaignAudience,
    /// Where the value of each variable comes from.
    pub values: BTreeMap<String, ValueFrom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta_chooses: Option<MetaChooses>,
    /// From a form: the template's language, when it exists in several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// From a form: the most one delivery may cost in this campaign.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest_price: Option<f64>,
    /// From a form: the day and the time it is meant to go out, which a draft keeps until it is
    /// started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// From a form: the name it had before, when that changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// People of one of the owner's lists.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignAudience {
    pub list: String,
    /// One entry for each column that narrows the list.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub filters: BTreeMap<String, Keeps>,
    /// The only people to take. Empty takes everybody the filters keep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leave_out: Vec<Value>,
}

/// Which rows a filter keeps: some values, or a stretch of days or numbers.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Keeps {
    Values(Vec<Value>),
    Between(Between),
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Between {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Value>,
}

/// Where the value of a variable comes from.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueFrom {
    /// A column of the list, so it differs for each person.
    Column(String),
    /// The same text for everybody.
    Text(String),
}

/// Meta chooses who of the audience gets it, within a budget.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaChooses {
    pub looks_for: LooksFor,
    /// In the whole unit of the account's currency, such as rupees.
    pub budget: f64,
    pub budget_is: BudgetIs,
    /// The day and the time it ends. Missing: it goes on until somebody ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    /// An earlier campaign whose people don't get this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave_out_campaign: Option<String>,
    /// From a form: the day and the time it begins, which a draft keeps until it is started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LooksFor {
    #[serde(rename = "most deliveries")]
    Deliveries,
    #[serde(rename = "most link taps")]
    LinkTaps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetIs {
    #[serde(rename = "in total")]
    InTotal,
    #[serde(rename = "each day")]
    EachDay,
}

/// A saved draft with everything a person looks at before it goes out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCampaign {
    pub name: String,
    /// How many people get it.
    pub people: u64,
    /// Why others don't get it, in the words of the screen, and how many.
    pub left_out: Vec<(String, u64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<Money>,
    /// How many get it on each day.
    pub days: Vec<u64>,
}

library!(SaveCampaign, "save_campaign", Inside, Add "campaigns", SavedCampaign);

/// Sends a campaign now, or on a day and at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartCampaign {
    pub campaign: String,
    /// Like 2027-01-02 10:00, on the workspace's clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartedCampaign {
    pub name: String,
    pub state: String,
    /// In seconds since 1970 (UTC).
    pub goes_out_at: i64,
}

library!(StartCampaign, "start_campaign", Many, Change "campaigns", StartedCampaign);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeCampaign {
    pub campaign: String,
    #[serde(rename = "do")]
    pub action: CampaignAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CampaignAction {
    Duplicate,
    #[serde(rename = "move to drafts")]
    MoveToDrafts,
    Pause,
    Resume,
}

library!(ChangeCampaign, "change_campaign", Inside, Change "campaigns", Stands);

/// Ends a campaign for good. Nobody else gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndCampaign {
    pub campaign: String,
}

/// How many people got it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedCampaign {
    pub sent: u64,
}

library!(EndCampaign, "end_campaign", Final, Change "campaigns", EndedCampaign);

/// Sends a campaign to the people who are still waiting for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendRest {
    pub campaign: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentRest {
    /// How many go out now.
    pub going_out: u64,
    pub left_out: u64,
}

library!(SendRest, "send_rest", Many, Change "campaigns", SentRest);

/// Says what Meta may change in offers by itself, what it is told, and what one may cost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetOffers {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta_may: Option<MetaMay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_taps: Option<bool>,
    /// The template the price is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// For one delivery, in the whole unit of the currency. Zero means Meta's price.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highest_price: Option<f64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub other_countries: BTreeMap<String, f64>,
}

/// Meta's own changes, each on or off. What is missing stays as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetaMay {
    #[serde(rename = "image filtering", skip_serializing_if = "Option::is_none")]
    pub image_filtering: Option<bool>,
    #[serde(
        rename = "headline extraction",
        skip_serializing_if = "Option::is_none"
    )]
    pub headline_extraction: Option<bool>,
    #[serde(
        rename = "tap-target title extraction",
        skip_serializing_if = "Option::is_none"
    )]
    pub tap_target_title: Option<bool>,
    #[serde(rename = "text formatting", skip_serializing_if = "Option::is_none")]
    pub text_formatting: Option<bool>,
    #[serde(rename = "auto promotion tag", skip_serializing_if = "Option::is_none")]
    pub promotion_tag: Option<bool>,
    #[serde(
        rename = "hyperlink formatting",
        skip_serializing_if = "Option::is_none"
    )]
    pub hyperlink_formatting: Option<bool>,
}

/// The settings as they stand, and what Meta expects of a price.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OffersStand {
    pub settings: SetOffers,
    /// Of the people it is sent to, how many get it: from and to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<(u64, u64)>,
}

library!(SetOffers, "set_offers", Inside, Change "templates", OffersStand);
