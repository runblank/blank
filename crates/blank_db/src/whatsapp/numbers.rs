//! The connected numbers.

use super::StoredObject;
use super::kept::kept;

kept! {
    "whatsapp.numbers",
    "name = {}",
    "name phone on_phone state !state_at @stopped_until stopped_why can_call blue_tick \
     username people_a_day people_left_today catalog_link problem meta_id account_id \
     shown_name quality !connected_at history_percent @calls_stopped_until \
     calls_stopped_why @voicemail_forced_at show_catalog show_cart profile calls new_chat \
     phone_system hold_on_new_code @blue_tick_asked_at @pin_set_at storage",
    /// One connected number. It has no `Debug`, so that its phone number is never printed
    /// by accident. Moments are seconds since 1970 (UTC).
    pub struct WhatsAppNumber {
        /// What the team calls it. Everything of the number names it.
        pub name: String,
        pub phone: String,
        /// Whether it is also used on a phone, and not only in Blank.
        pub on_phone: bool,
        /// `working`, `disconnected`, `stopped` or `locked`, and since when.
        pub state: String,
        pub state_at: i64,
        pub stopped_until: Option<i64>,
        pub stopped_why: Option<String>,
        pub can_call: bool,
        pub blue_tick: bool,
        pub username: Option<String>,
        /// How many people can be written to first in a day, and how many are left now.
        pub people_a_day: Option<i32>,
        pub people_left_today: Option<i32>,
        pub catalog_link: Option<String>,
        /// What has to be fixed, in words.
        pub problem: Option<String>,
        /// Meta's own ids of the number and its account.
        pub meta_id: Option<String>,
        pub account_id: Option<String>,
        /// The name customers see.
        pub shown_name: Option<String>,
        pub quality: Option<String>,
        pub connected_at: i64,
        /// How much of the old chats has come in, while they are coming.
        pub history_percent: Option<i16>,
        pub calls_stopped_until: Option<i64>,
        pub calls_stopped_why: Option<String>,
        pub voicemail_forced_at: Option<i64>,
        pub show_catalog: bool,
        pub show_cart: bool,
        /// Settings as Meta has them.
        pub profile: StoredObject,
        pub calls: StoredObject,
        pub new_chat: StoredObject,
        /// The phone system without its password, which is never in the database.
        pub phone_system: Option<StoredObject>,
        pub hold_on_new_code: bool,
        pub blue_tick_asked_at: Option<i64>,
        pub pin_set_at: Option<i64>,
        pub storage: Option<String>,
    }
}
