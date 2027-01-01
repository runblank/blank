//! Flows: Meta's own forms that open inside WhatsApp, and what people fill in.

use serde::{Deserialize, Serialize};

use crate::FileRef;

/// A flow as the form holds it and as it is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flow {
    pub name: String,
    /// The list the answers are saved in. Missing when they are only shown in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers_go_to: Option<String>,
    /// What the message says that opens it, and the words on its button.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub label: String,
    pub screens: Vec<FlowScreen>,
}

/// One screen of a flow.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowScreen {
    pub title: String,
    #[serde(default)]
    pub button: String,
    pub parts: Vec<FlowPart>,
}

/// One part of a screen: a text, a picture or a question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowPart {
    pub kind: FlowPartKind,
    /// The question, the words of a text, or the path of a picture.
    pub ask: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub helper: String,
    /// They can't go on without it.
    #[serde(default)]
    pub must: bool,
    /// The column of the list the answer is saved in. Missing when it isn't saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// What a short answer may be.
    #[serde(default, skip_serializing_if = "AnswerKind::is_text")]
    pub takes: AnswerKind,
    /// How many photos or documents they can add.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to: Option<u32>,
}

/// The parts Meta has, by its own names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowPartKind {
    #[serde(rename = "large heading")]
    LargeHeading,
    #[serde(rename = "small heading")]
    SmallHeading,
    Body,
    Caption,
    Image,
    #[serde(rename = "short answer")]
    ShortAnswer,
    Paragraph,
    #[serde(rename = "date picker")]
    DatePicker,
    Calendar,
    #[serde(rename = "single choice")]
    SingleChoice,
    #[serde(rename = "multiple choice")]
    MultipleChoice,
    Dropdown,
    #[serde(rename = "opt-in")]
    OptIn,
    Photos,
    Documents,
}

/// What a short answer may be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnswerKind {
    #[default]
    Text,
    Number,
    Email,
    Phone,
    Password,
    Passcode,
}

impl AnswerKind {
    /// Nothing else was asked for, so it needn't be said.
    fn is_text(&self) -> bool {
        *self == AnswerKind::Text
    }
}

/// What somebody filled in in a flow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowAnswers {
    /// The flow's name.
    pub flow: String,
    pub answers: Vec<FlowAnswer>,
    /// The list it was saved in, when it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_in: Option<String>,
}

/// One question with its answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowAnswer {
    pub ask: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub answer: Answered,
}

/// An answer, in the shape its question has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Answered {
    Text(String),
    /// A day, written like 2027-01-31.
    Day(String),
    Choices(Vec<String>),
    Yes(bool),
    Files(Vec<FileRef>),
}
