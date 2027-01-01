//! What was written in a chat, with the calls in between.

use super::kept::kept;
use super::{Stored, StoredObject};

kept! {
    "whatsapp.messages",
    "id = {}",
    "=id chat from_customer sent_by kind text answers file !at state why @try_again_at $cost \
     campaign number meta_id content login by_agent on_phone template language currency error \
     @delivered_at @read_at @failed_at @edited_at @deleted_at reactions @pinned_at \
     @pinned_until @played_at transcript members",
    /// One message. It has no `Debug`, so that its words are never printed by accident.
    /// Moments are seconds since 1970 (UTC).
    pub struct WhatsAppMessage {
        pub id: String,
        pub chat: String,
        pub from_customer: bool,
        /// Who wrote it: somebody of the team, or in a group the one who wrote.
        pub sent_by: Option<String>,
        /// The kind of its content, and its words alone.
        pub kind: String,
        pub text: String,
        /// The id of the message it replies to.
        pub answers: Option<String>,
        /// Where its file lies in the workspace's files folder.
        pub file: Option<String>,
        pub at: i64,
        /// `sending`, `accepted`, `held`, `delivered`, `read` or `failed`. Missing on what a
        /// customer wrote.
        pub state: Option<String>,
        pub why: Option<String>,
        pub try_again_at: Option<i64>,
        /// What Meta charged, in ten-thousandths of the currency.
        pub cost: Option<i64>,
        pub campaign: Option<String>,
        pub number: String,
        pub meta_id: Option<String>,
        /// All that it holds, as it is drawn and sent.
        pub content: StoredObject,
        pub login: Option<String>,
        pub by_agent: bool,
        pub on_phone: bool,
        pub template: Option<String>,
        pub language: Option<String>,
        pub currency: Option<String>,
        /// Meta's own number for why it failed.
        pub error: Option<i32>,
        pub delivered_at: Option<i64>,
        pub read_at: Option<i64>,
        pub failed_at: Option<i64>,
        pub edited_at: Option<i64>,
        pub deleted_at: Option<i64>,
        pub reactions: Stored<Vec<serde_json::Value>>,
        pub pinned_at: Option<i64>,
        pub pinned_until: Option<i64>,
        pub played_at: Option<i64>,
        /// The words of a voice message.
        pub transcript: Option<String>,
        /// In a group: how far it got with each member.
        pub members: Stored<Vec<serde_json::Value>>,
    }
}
