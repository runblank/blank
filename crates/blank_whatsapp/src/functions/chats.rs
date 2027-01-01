//! What can be done in a chat.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{AskedFor, Content, ListSection, Money};

use super::{Done, Sent, library};

/// Sends one message to one person or one group.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendMessage {
    /// A chat's id, a group's id, or a phone number with its country code.
    pub to: String,
    /// The name of the number it goes out from. Missing: the one the chat is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The id of the message this answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<Add>,
    /// From a form: the finished message, in place of `text` and `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Box<Content>>,
}

/// The one thing that goes with the text.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Add {
    /// The full paths of photos, videos or documents.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker: Option<String>,
    /// The path of a sound file that arrives as a voice message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<AddList>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<AddLink>,
    /// The words on a button that calls the business.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_button: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<AddCard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<AddLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<AddContact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask_for: Option<AskedFor>,
    /// The name of a published flow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// Codes from the catalog, or `all` for the whole of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub products: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddList {
    pub button: String,
    pub sections: Vec<ListSection>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddLink {
    pub label: String,
    pub address: String,
}

/// A card with a label and its address, or with up to two answers.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddCard {
    /// The path of a picture or a video.
    pub picture: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub address: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddLocation {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub address: String,
    /// From a form: a link to the map, for a place only Google knows the two numbers of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddContact {
    pub name: String,
    pub phone: String,
}

library!(SendMessage, "send_message", Person, Add "messages", Sent);

/// Sends one approved template to one person or one group.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendTemplate {
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub template: String,
    /// Only when the template exists in several languages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// One value for each variable.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

/// A template that Meta took.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentTemplateTo {
    /// Who got it.
    pub to: String,
    pub message: String,
    pub state: String,
    /// About what Meta charges. Missing when it isn't known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<Money>,
}

library!(SendTemplate, "send_template", Person, Add "messages", SentTemplateTo);

/// Sends one failed message once more, unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendAgain {
    pub message: String,
}

library!(SendAgain, "send_again", Person, Add "messages", Sent);

/// Reacts to a message, or pins it in a group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkMessage {
    pub message: String,
    #[serde(rename = "do")]
    pub action: MarkAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    /// How long it stays pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkAction {
    React,
    #[serde(rename = "take reaction off")]
    TakeReactionOff,
    Pin,
    Unpin,
}

library!(MarkMessage, "mark_message", Person, Add "messages", Done);

/// Blocks or unblocks somebody, or says that they are still the same person after their security
/// code changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangePerson {
    pub chat: String,
    #[serde(rename = "do")]
    pub action: PersonAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonAction {
    Block,
    Unblock,
    #[serde(rename = "same person")]
    SamePerson,
}

library!(ChangePerson, "change_person", Inside, Change "chats", Done);
