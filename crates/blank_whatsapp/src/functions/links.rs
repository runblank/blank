//! What can be done with links, new chats and greetings for ads.

use serde::{Deserialize, Serialize};

use super::{Done, library};

/// Saves a link with its QR code. It opens a chat or a call.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveLink {
    /// Where it will be put, like Van or Shop window.
    pub name: String,
    pub number: String,
    #[serde(default)]
    pub opens: LinkOpens,
    /// Filled in for whoever opens the chat.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first_message: String,
    /// From a form: the name of the one that is changed. Missing when a new one is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkOpens {
    #[default]
    Chat,
    Call,
}

/// The link's address, and where its QR code lies in the workspace's files folder as a PNG and
/// as an SVG file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLink {
    pub address: String,
    pub png: String,
    pub svg: String,
}

library!(SaveLink, "save_link", Inside, Add "links", SavedLink);

/// Says what somebody sees who opens a new chat with a number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetNewChat {
    pub number: String,
    /// Questions they can tap. Missing: as they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<String>>,
    /// What they can type after a slash. Missing: as they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<ChatCommand>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatCommand {
    pub name: String,
    pub does: String,
}

library!(SetNewChat, "set_new_chat", Inside, Change "numbers", SetNewChat);

/// Saves what somebody sees first who comes from an ad.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveAdGreeting {
    pub name: String,
    /// Missing from a form, because an ad brings its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first_message: String,
    /// From a form: the name of the one that is changed. Missing when a new one is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

library!(SaveAdGreeting, "save_ad_greeting", Inside, Add "links", SaveAdGreeting);

/// Saves a link where people sign up for offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveSignupLink {
    pub name: String,
    pub number: String,
    /// What they get, and how often.
    pub sign_up_for: String,
    /// What they get once they have signed up. `{{promo_code}}` puts the code in.
    pub message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// The list they are saved in.
    pub save_in: String,
    pub privacy_policy: String,
    /// Off closes the sign-up, and the link stays.
    #[serde(default = "yes")]
    pub on: bool,
    /// From a form: the business's website.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub website: String,
    /// From a form: the name of the one that is changed. Missing when a new one is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

fn yes() -> bool {
    true
}

library!(SaveSignupLink, "save_signup_link", Inside, Add "links", SavedLink);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveLink {
    pub kind: LinkKind,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Link,
    #[serde(rename = "ad greeting")]
    AdGreeting,
}

library!(RemoveLink, "remove_link", Final, Delete "links", Done);
