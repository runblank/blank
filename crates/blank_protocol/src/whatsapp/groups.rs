//! WhatsApp groups and who is in them. What is written in one is read like any chat.

use blank_whatsapp::FileRef;
use serde::{Deserialize, Serialize};

use super::ListOf;

/// One group as a list shows it. Its id is also the id of its chat.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupLine {
    pub id: String,
    pub name: String,
    pub number: String,
    pub state: GroupState,
    pub people: u32,
    /// How many want to join.
    pub asked: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GroupState {
    /// Meta hasn't said yet that it is made.
    Making,
    /// Meta didn't make it, for a reason in words.
    Failed {
        why: String,
    },
    Open,
    /// The business deleted it.
    Deleted {
        at: i64,
    },
    /// WhatsApp closed it.
    Closed {
        at: i64,
    },
}

/// Names one group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupOf {
    pub id: String,
}

/// One group with its people.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub line: GroupLine,
    pub about: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo: Option<FileRef>,
    /// The address that lets somebody join. Missing once the group is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Somebody of the team lets each person in. Otherwise anyone with the link joins.
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_write_until: Option<i64>,
    /// Meta hasn't answered yet what it was asked last, such as another name.
    #[serde(default)]
    pub waits: bool,
    /// Why Meta didn't do it, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Meta still checks the template that carries the link. Until it is done, only who wrote
    /// in the last 24 hours can get the link.
    #[serde(default)]
    pub link_in_review: bool,
    pub members: Vec<Member>,
    /// Who wants to join, the longest waiting first.
    pub asked: Vec<Member>,
}

/// Somebody in a group, or who wants to be.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// Their id in this group.
    pub id: String,
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// When they joined or asked to.
    pub at: i64,
    /// Meta hasn't answered yet what it was asked about them.
    #[serde(default)]
    pub waits: bool,
    /// Why Meta didn't do it, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// Asks for a part of the people who can get the link to a group.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPeopleOf {
    /// The group's id.
    pub group: String,
    pub list: ListOf,
}

/// Somebody with a phone number who isn't in the group.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPerson {
    pub person: String,
    pub phone: String,
    /// When they last wrote to the group's number. Only within the last 24 hours, in which the
    /// link costs nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrote_at: Option<i64>,
}
