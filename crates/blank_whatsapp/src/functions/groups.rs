//! What can be done with WhatsApp groups.

use serde::{Deserialize, Serialize};

use super::{Done, library};

/// Makes a group, or changes one.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveGroup {
    /// The group's id, to change one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// The path of a square picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
    /// The name of a number with the blue tick that is only in Blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joining: Option<Joining>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Joining {
    #[default]
    #[serde(rename = "anyone with the link")]
    Anyone,
    #[serde(rename = "people you approve")]
    Approved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGroup {
    /// The group's id.
    pub group: String,
}

library!(SaveGroup, "save_group", Inside, Add "groups", SavedGroup);

/// Sends people the link that lets them join.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendGroupLink {
    pub group: String,
    pub to: Vec<String>,
    /// Makes a new link first. The old one stops working.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new_link: bool,
}

/// The ids of the messages, in the order the people were named.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentLinks {
    pub messages: Vec<String>,
}

library!(SendGroupLink, "send_group_link", Person, Add "messages", SentLinks);

/// Lets people in, turns them away, or takes them out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeMembers {
    pub group: String,
    pub people: Vec<String>,
    #[serde(rename = "do")]
    pub action: MemberAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberAction {
    Approve,
    Reject,
    Remove,
}

/// Who is in the group now.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Members {
    pub people: Vec<String>,
}

library!(ChangeMembers, "change_members", Inside, Change "group_members", Members);

/// Deletes a group for everybody in it. Its chat stays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteGroup {
    pub group: String,
}

library!(DeleteGroup, "delete_group", Final, Delete "groups", Done);
