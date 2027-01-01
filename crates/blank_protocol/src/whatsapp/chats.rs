//! The list of chats and what stands around one chat.

use blank_core::{ColumnKind, SheetRef};
use blank_whatsapp::{Content, FileRef, Money};
use serde::{Deserialize, Serialize};

use super::{CallKind, MessageState};

/// One chat as the list shows it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatLine {
    pub id: String,
    /// What the person or group is called. Empty when only a number or username is known.
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// The number of the business it is on.
    pub number: String,
    pub is_group: bool,
    /// How many messages nobody has seen.
    pub unread: u32,
    /// Nobody has answered yet.
    pub waiting: bool,
    pub blocked: bool,
    /// When the newest line came.
    pub at: i64,
    /// The newest line, or the one that was found by searching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<LastLine>,
}

/// The line of a chat that the list shows.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum LastLine {
    Message {
        /// The message's id, to open the chat where it stands.
        id: String,
        from_customer: bool,
        /// Who wrote it, in a group.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<MessageState>,
        /// It failed before Meta had it.
        #[serde(default)]
        never_left: bool,
        content: Box<Content>,
    },
    Call {
        id: String,
        kind: CallKind,
        seconds: u32,
    },
    /// The customer paid an order.
    Paid { amount: Money },
}

/// Asks for one chat: by its id, or by the number of the business and the person's phone
/// number, when it isn't known whether there is one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatOf {
    Id(String),
    With { number: String, phone: String },
}

/// What stands around one chat. What was written in it is read on its own.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    pub number: String,
    pub is_group: bool,
    pub waiting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub customer_wrote_at: Option<i64>,
    /// Until when anything can be written. Missing or past: only a template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_write_until: Option<i64>,
    pub calls: MayCall,
    /// How many calls in a row they didn't answer.
    pub unanswered_calls: u32,
    /// What Meta charges about for a minute of a call to them. Missing when Blank doesn't know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_price: Option<Money>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_at: Option<i64>,
    /// Their security code changed, and nobody has said yet that it is the same person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_changed_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offers_stopped_at: Option<i64>,
    /// Meta lets this business write without a template once the 24 hours are over, as long
    /// as it is no offer.
    #[serde(default)]
    pub without_template: bool,
    /// When a message was sent without a template that Meta read as an offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_as_offer_at: Option<i64>,
    /// The ad they came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ad: Option<FromAd>,
    /// Until when messages to them cost nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_until: Option<i64>,
    /// The messages pinned in a group, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<Pinned>,
}

/// A row of one of the owner's lists that belongs to whoever a chat is with.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// What its list is called.
    pub list: String,
    /// What the row is called.
    pub name: String,
    /// The sheet its name opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<SheetRef>,
    pub values: Vec<RecordValue>,
}

/// What one column of it holds.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordValue {
    pub label: String,
    pub kind: ColumnKind,
    /// As the list shows it.
    pub value: String,
}

/// Whether the business may call somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "may", rename_all = "snake_case")]
pub enum MayCall {
    /// They haven't allowed it. They have to be asked first.
    #[default]
    No,
    /// They were asked and haven't answered yet.
    Asked {
        at: i64,
        /// When Meta lets the business ask once more. It can be over already.
        again_at: i64,
    },
    Until {
        until: i64,
    },
    Always,
}

/// The ad somebody came from.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct FromAd {
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileRef>,
    /// Where the ad stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// When they came. An answer within a day makes the messages after it free.
    pub at: i64,
}

/// A message pinned in a group.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Pinned {
    pub message: String,
    pub content: Content,
    pub until: i64,
}

/// Somebody with a phone number in one of the owner's lists.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonFound {
    pub person: String,
    pub phone: String,
    /// The names of the lists they are in.
    pub lists: Vec<String>,
}
