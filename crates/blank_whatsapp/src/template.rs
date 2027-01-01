//! Templates: the messages Meta reviews before a business may send them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ButtonKind, Header, TemplateKind};

/// A template as the form holds it and as it is kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub name: String,
    pub language: String,
    pub category: Category,
    pub kind: TemplateKind,
    /// Whether variables are numbers or names, in the header and in the message.
    pub variables: VariableKind,
    pub header: Header,
    /// A realistic value for the variable of the header, by its number or name.
    pub header_samples: BTreeMap<String, String>,
    pub body: String,
    /// A realistic value for each variable of the message, by its number or name.
    pub samples: BTreeMap<String, String>,
    pub footer: String,
    pub buttons: Vec<TemplateButton>,
    /// What can be chosen for a login code. Its words are Meta's own.
    pub code: CodeText,
    /// After how many seconds Meta stops trying to deliver it. Missing: Meta's own time.
    pub deliver_within: Option<u32>,
    /// What Meta may change by itself in this template. Missing: as set for all offers.
    pub changes: Option<OfferChanges>,
    /// The most one delivery may cost. Missing: Meta's price.
    pub highest_price: Option<HighestPrice>,
    /// The name of the ready template this is, used unchanged.
    pub ready: Option<String>,
    /// What Meta takes for each variable of a ready template, in its own words, such as `AMOUNT`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub ready_types: BTreeMap<String, String>,
}

/// Meta's three categories, by its own names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    #[default]
    Marketing,
    Utility,
    Authentication,
}

/// How variables are written: `{{1}}` or `{{first_name}}`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableKind {
    #[default]
    Number,
    Name,
}

/// One button under a template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateButton {
    pub kind: ButtonKind,
    #[serde(default)]
    pub text: String,
    /// The address, the phone number, the flow's name or the sample code.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The address ends with a part that differs for each person.
    #[serde(default)]
    pub dynamic: bool,
    /// The whole address with a sample of that part.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sample: String,
    /// The calling code of the phone number's country, such as 91.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub country: String,
}

impl TemplateButton {
    pub fn new(kind: ButtonKind, text: impl Into<String>) -> TemplateButton {
        TemplateButton {
            kind,
            text: text.into(),
            value: String::new(),
            dynamic: false,
            sample: String::new(),
            country: String::new(),
        }
    }
}

/// What can be chosen for a login code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeText {
    /// Adds the sentence that says not to share the code.
    pub security: bool,
    /// Says after how many minutes the code expires. Zero while nothing is filled in.
    pub expires_minutes: Option<u32>,
    pub button: String,
}

impl Default for CodeText {
    /// As Meta has it when nobody has chosen anything.
    fn default() -> CodeText {
        CodeText {
            security: true,
            expires_minutes: Some(10),
            button: "Copy code".to_string(),
        }
    }
}

/// What Meta may change by itself in an offer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OfferChanges {
    pub image_filtering: bool,
    pub headline_extraction: bool,
    pub tap_target_title: bool,
    pub text_formatting: bool,
    pub promotion_tag: bool,
    pub hyperlink_formatting: bool,
}

/// The most one delivery may cost, in the smallest unit of the account's currency.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighestPrice {
    pub price: i64,
    /// Other prices for single countries, by the country's name.
    #[serde(default)]
    pub countries: Vec<(String, i64)>,
}
