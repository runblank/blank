//! What was written in a chat, with the calls in between.

use blank_whatsapp::{Content, FileRef, Money, OrderState, Reaction};
use serde::{Deserialize, Serialize};

use super::{Call, PaymentState};

/// Asks for a part of a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagesOf {
    pub chat: String,
    #[serde(default)]
    pub place: Place,
    /// How many lines to read at most.
    pub count: u64,
}

/// Where in a chat to read. A line is named by the id of its message or call.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// The newest lines.
    #[default]
    End,
    /// The lines right before this one.
    Before(String),
    /// The lines right after this one.
    After(String),
    /// This line with as many before it as after it.
    Around(String),
}

/// A part of a chat, the oldest line first.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MessagePage {
    pub lines: Vec<Line>,
    /// There are older lines than these.
    pub more_before: bool,
    /// There are newer lines than these.
    pub more_after: bool,
}

/// One line of a chat.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum Line {
    Message(Box<Message>),
    Call(Box<Call>),
}

/// One message.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub from_customer: bool,
    /// Who wrote it: somebody of the team, or in a group the one who wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub at: i64,
    pub content: Content,
    /// How far it got. Missing on what a customer wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<MessageState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<i64>,
    /// Since when a voice message has been played.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub played_at: Option<i64>,
    /// In a group: who has read it, and who has only got it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read_by: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivered_to: Vec<String>,
    /// Why it failed or was held back, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Meta's own number for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<i32>,
    /// From when it can be sent again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub try_again_at: Option<i64>,
    /// The campaign it was sent with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<String>,
    /// The message it replies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Quoted>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_until: Option<i64>,
    /// The words of a voice message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
    /// How the payment it asks for stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment: Option<PaymentNow>,
    /// The web page behind its first link, as the customer's phone shows it. Only under what the
    /// business sent from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<WebPage>,
}

/// What a web page says of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPage {
    pub address: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileRef>,
}

/// How far a message to a customer got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageState {
    /// It waits for its turn or is on its way to Meta.
    Sending,
    Accepted,
    Delivered,
    Read,
    /// Meta held it back. It can be sent again later.
    Held,
    Failed,
}

/// The message another one replies to.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Quoted {
    /// Its id. Missing when Blank doesn't have it, because it is older than the chat here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub from_customer: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Box<Content>>,
}

/// How a payment stands now.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentNow {
    pub state: PaymentState,
    /// Since when it stands so. Once it was paid, when that was, also after it went back.
    pub at: i64,
    /// How it was paid, such as UPI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How far the order is. Missing as long as the customer was told nothing about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<OrderState>,
    /// The money that goes back, or went back, the oldest first. One that failed stands here
    /// until somebody tried again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refunds: Vec<RefundNow>,
    /// The money that came for the order when it was paid already, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub again: Vec<PaidAgain>,
    /// It goes to a UPI ID. Meta tells nothing of such a payment, and it is given back in the
    /// owner's own UPI app.
    #[serde(default)]
    pub by_upi: bool,
}

/// The same amount once more for an order that was paid already.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaidAgain {
    /// Its own number, which gives this money back and not the order's.
    pub number: String,
    pub at: i64,
    /// How it was paid, such as UPI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<String>,
    /// What of it goes back, or went back, as for the order itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refunds: Vec<RefundNow>,
}

/// How a refund stands now.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefundNow {
    pub amount: Money,
    pub state: RefundState,
    /// It goes at once, and not within days.
    pub instant: bool,
    pub at: i64,
    /// What to say when it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefundState {
    OnItsWay,
    Refunded,
    /// The money didn't go back, so it can be tried again.
    Failed,
}

/// Why messages didn't arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
    /// The phone number may not be on WhatsApp.
    NotOnWhatsApp,
    /// Meta held it back, because they get many offers or for another reason of its own.
    HeldBack,
    /// They stopped the offers of the business.
    OffersStopped,
    /// The highest price was too low, or the quality.
    Price,
    /// The offer of a campaign ended before it was their turn.
    OfferEnded,
    Other,
}

/// One reason with how many messages it stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub why: WhyNot,
    pub count: u64,
}
