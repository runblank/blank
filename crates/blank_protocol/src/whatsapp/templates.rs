//! The templates, their results, their groups and the ready ones of Meta's library.

use blank_whatsapp::{Category, Money, Template};
use serde::{Deserialize, Serialize};

use super::{Listed, Reason};

/// A part of the list of templates.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplatePage {
    pub list: Listed<TemplateLine>,
    /// How many templates Meta allows.
    pub most: u64,
    /// When the list was last read from Meta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<i64>,
}

/// One template as the list shows it. Its name and its language belong to it together.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateLine {
    pub name: String,
    pub language: String,
    pub category: Category,
    pub state: TemplateState,
    /// How good Meta finds it, once enough people got it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    /// The words of its message, with the variables in it.
    pub text: String,
    pub delivered: u64,
    pub read: u64,
    pub edited_at: i64,
    /// When it was last sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateState {
    Draft,
    InReview,
    Active,
    Paused,
    Disabled,
    Rejected,
    Archived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    High,
    Medium,
    Low,
}

/// Names one template.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TemplateOf {
    pub name: String,
    pub language: String,
}

/// One template with everything that is known about it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateFound {
    pub template: Template,
    /// What replaces it once it is submitted, while somebody edits one that Meta has. A form
    /// goes on with this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Template>,
    pub state: TemplateState,
    /// Since when it stands like this.
    pub state_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    /// Why Meta rejected, paused or disabled it, in Meta's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sendable_again_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_lock: Option<EditLock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<Moves>,
    pub edited_at: i64,
    pub sent: u64,
    pub delivered: u64,
    pub read: u64,
    pub tapped: u64,
    /// The group it is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

/// Until when Meta doesn't let an active template be edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditLock {
    pub until: i64,
    /// All the edits of 30 days are used up, and not only the one of the day.
    pub used_up: bool,
}

/// Meta puts the template into another category.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moves {
    pub to: Category,
    /// When it moves, or moved when that has passed.
    pub on: i64,
    /// What one message costs before and after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<(Money, Money)>,
}

/// Asks for the results of one template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateResultsOf {
    pub template: TemplateOf,
    /// How many days back, today included.
    pub days: u32,
}

/// What became of the messages of one template.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateResults {
    /// Every day of the time that was asked for, the oldest first.
    pub days: Vec<TemplateDay>,
    /// The currency of the cost of each day.
    pub currency: String,
    /// Similar businesses in the same country, when Meta says something about them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compared: Option<Compared>,
    /// Why messages were not delivered, the most frequent first.
    pub not_delivered: Vec<Reason>,
}

/// One day of a template. The cost is a whole number of the smallest unit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateDay {
    /// As `YYYY-MM-DD`.
    pub day: String,
    pub sent: u64,
    pub delivered: u64,
    pub read: u64,
    pub tapped: u64,
    pub cost: i64,
}

/// What the best quarter of similar businesses reach, in percent of the delivered messages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    /// The country of the business, as an ISO code of two letters.
    pub country: String,
    /// The day it was compared, as `YYYY-MM-DD`.
    pub day: String,
    pub read: f64,
    pub tapped: f64,
}

/// One group of templates.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateGroup {
    pub name: String,
    pub about: String,
    pub edited_at: i64,
    pub sent: u64,
    pub delivered: u64,
    pub read: u64,
    /// Its templates, each with how many of it were delivered.
    pub templates: Vec<(TemplateOf, u64)>,
}

/// A ready template of Meta's library.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadyTemplate {
    pub template: Template,
    /// Meta's words for what it is about and for whom.
    pub topic: String,
    pub use_case: String,
    pub industries: Vec<String>,
}
