//! How WhatsApp stands: the numbers, the counts on the tabs, a ringing call and what is wrong.

use blank_whatsapp::Money;
use serde::{Deserialize, Serialize};

/// How WhatsApp stands for the person who asks. Without a number they may see, everything
/// in it is empty.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    /// The numbers the person may see, in the order they were connected.
    pub numbers: Vec<Number>,
    pub counts: Counts,
    /// Calls that wait for somebody to take them, the oldest first.
    pub ringing: Vec<Ringing>,
    /// How many templates have come in so far, while they are copied for the first time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub templates_coming: Option<u64>,
    /// What has to be known or fixed, the most serious first.
    pub problems: Vec<Problem>,
    /// When somebody asked Meta to look again at what it holds back from the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_asked_at: Option<i64>,
}

/// One connected number.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Number {
    /// What the team calls it.
    pub name: String,
    pub phone: String,
    /// It is also used on a phone, and not only in Blank.
    pub on_phone: bool,
    pub state: NumberState,
    /// It can take and make calls in Blank.
    pub can_call: bool,
    pub blue_tick: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// How many people can be written to first in a day, and how many of them are left
    /// now. Missing when Meta sets no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people_a_day: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people_left_today: Option<u32>,
    /// How much of the old chats has come in, from 0 to 100, while they are coming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_percent: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberState {
    #[default]
    Working,
    Disconnected,
    /// Meta has stopped its messages for a while.
    Stopped,
    /// Meta has locked its account.
    Locked,
}

/// The counts on the tabs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Chats that wait for an answer.
    pub not_answered: u64,
    /// Calls nobody took and nobody called back.
    pub missed: u64,
    pub templates: u64,
    pub flows: u64,
    pub campaigns: u64,
    /// How many of the campaigns still wait for their time, and how many are drafts.
    pub scheduled: u64,
    pub drafts: u64,
    pub links: u64,
    pub ad_greetings: u64,
    /// Every sign-up link, and how many of them are on.
    pub signup_links: u64,
    pub signup_links_on: u64,
    /// The products of the catalog. Missing while no catalog is set up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub products: Option<u64>,
}

/// A call that waits for somebody to take it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ringing {
    pub call: String,
    pub chat: String,
    /// The caller's name. Empty when only the phone number is known.
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// The number they call.
    pub number: String,
    pub since: i64,
}

/// Something that is wrong, or soon will be. The words for it are the screen's.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Problem {
    /// Blank can't reach Meta, so what it shows of Meta's is from this time.
    NotReached { since: i64 },
    /// Meta has locked the whole account.
    Locked { at: i64 },
    /// Meta has stopped every message.
    MessagesStopped { until: i64 },
    /// Meta has stopped templates. Who wrote in the last 24 hours can be answered.
    TemplatesStopped { until: i64 },
    /// A number no longer works in Blank, because nobody opened WhatsApp on its phone or
    /// because it was disconnected there.
    Disconnected {
        number: String,
        at: i64,
        phone_unused: bool,
        /// Somebody disconnected it on its phone.
        #[serde(default)]
        on_its_phone: bool,
    },
    /// Meta has stopped the calls of a number. People can still call it.
    CallsStopped { number: String, until: i64 },
    /// Meta has stopped the calls of people to a number.
    CallsInStopped { number: String, until: i64 },
    /// Meta has no card to charge.
    NoCard,
    /// The card at Meta could not be charged.
    CardFailed { at: i64 },
    /// The money added at Meta is used up.
    MoneyUsedUp,
    /// The money added at Meta soon runs out.
    MoneyLow { left: Money },
    /// The account pays in a currency that no longer reaches people in the country.
    Currency {
        /// The currency it pays in, and the one it needs.
        now: String,
        needs: String,
        from: i64,
    },
    /// Meta is still checking the name customers see.
    NameInReview { number: String },
    /// People blocked or reported messages of a number.
    LowQuality { number: String },
    /// Meta hasn't verified the business yet.
    NotVerified,
}
