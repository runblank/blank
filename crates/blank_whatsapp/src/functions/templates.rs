//! What can be done with templates.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ButtonKind, Category, Refusal, Template};

use super::{Done, Stands, library};

/// Looks through the templates Meta has ready.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FindReadyTemplate {
    /// What it is for, in English.
    pub words: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
}

/// One template Meta has ready. It is approved at once as long as its words stay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadyTemplate {
    pub name: String,
    pub text: String,
    /// What kind of value each variable takes.
    pub takes: BTreeMap<String, String>,
}

library!(FindReadyTemplate, "find_ready_template", Looks, See "templates", Vec<ReadyTemplate>);

/// Saves a draft.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveTemplate {
    pub name: String,
    pub language: String,
    pub category: Category,
    pub text: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub samples: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<TemplateParts>,
    /// The fields of a special kind, with its name in `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub special: Option<serde_json::Map<String, serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_template: Option<String>,
    /// From a form: the whole template, in place of the fields above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Box<Template>>,
    /// From a form: the name and the language of the template it was opened with. Missing for a
    /// new one, so that it never takes the place of another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<(String, String)>,
}

/// What stands around the message.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TemplateParts {
    /// A text, or the path of a picture, a video or a PDF.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub header: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub footer: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<PartButton>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartButton {
    pub kind: ButtonKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The address, the phone number, the flow or the code.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
}

/// The draft as it was saved, and what is still wrong with it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTemplate {
    pub draft: Template,
    /// Empty when it can go to Meta.
    pub mistakes: Vec<Refusal>,
}

library!(SaveTemplate, "save_template", Inside, Add "templates", SavedTemplate);

impl SaveTemplate {
    /// Saves what a form holds.
    pub fn from_form(template: Template) -> SaveTemplate {
        SaveTemplate {
            name: template.name.clone(),
            language: template.language.clone(),
            category: template.category,
            text: template.body.clone(),
            form: Some(Box::new(template)),
            ..SaveTemplate::default()
        }
    }
}

/// Submits a draft to Meta's review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitTemplate {
    pub name: String,
    pub language: String,
}

library!(SubmitTemplate, "submit_template", Inside, Change "templates", Stands);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeTemplate {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(rename = "do")]
    pub action: TemplateAction,
    /// From a form: others that are put away or taken back at the same time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<TemplatePicked>,
}

/// One template in one language, picked in a list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplatePicked {
    pub name: String,
    pub language: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateAction {
    Duplicate,
    Archive,
    Unarchive,
    #[serde(rename = "ask Meta for a review")]
    AskForReview,
}

library!(ChangeTemplate, "change_template", Inside, Change "templates", Stands);

/// Deletes templates here and at Meta.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteTemplate {
    pub names: Vec<String>,
    /// Only in this language. Missing: in every language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// From a form: the ones picked in the list, instead of names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picked: Vec<TemplatePicked>,
}

/// The names of what was deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deleted {
    pub deleted: Vec<String>,
}

library!(DeleteTemplate, "delete_template", Final, Delete "templates", Deleted);

/// Holds the results of two templates against each other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompareTemplates {
    pub first: String,
    pub second: String,
    /// 7, 30, 60 or 90.
    pub days: u32,
    /// From a form: the languages they are in. Otherwise the one that was sent most often.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<[String; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compared {
    pub first: TemplateFigures,
    pub second: TemplateFigures,
}

/// How one template did in these days.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateFigures {
    pub name: String,
    pub language: String,
    pub sent: u64,
    pub delivered: u64,
    pub read: u64,
    pub tapped: u64,
    /// Missing when Meta doesn't compare the two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<BlockedBy>,
    /// Why people blocked it most often.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_reason: Option<String>,
}

/// Which of two templates more people blocked. Meta doesn't say how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockedBy {
    #[serde(rename = "fewer people")]
    Fewer,
    #[serde(rename = "more people")]
    More,
}

library!(CompareTemplates, "compare_templates", Looks, See "templates", Compared);

/// Puts templates into a group whose results are read together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveTemplateGroup {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub templates: Vec<String>,
    /// From a form: the name it had before, when that changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateGroup {
    pub name: String,
    pub note: String,
    pub templates: Vec<String>,
}

library!(SaveTemplateGroup, "save_template_group", Inside, Change "templates", TemplateGroup);

/// Takes a group away. Its templates stay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteTemplateGroup {
    pub name: String,
}

library!(DeleteTemplateGroup, "delete_template_group", Inside, Change "templates", Done);
