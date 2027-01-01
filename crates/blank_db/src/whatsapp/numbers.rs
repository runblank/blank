//! The connected numbers and the account at Meta that they share.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::kept::{kept, select};
use super::{StoredObject, WhatsAppBy, WhatsAppRow, read};
use crate::Database;

kept! {
    "whatsapp.numbers",
    "name = {}",
    "name phone on_phone state !state_at @stopped_until stopped_why can_call blue_tick \
     username people_a_day people_left_today catalog_link problem meta_id account_id \
     shown_name quality !connected_at history_percent @calls_stopped_until \
     calls_stopped_why @calls_in_stopped_until @voicemail_forced_at show_catalog show_cart profile calls new_chat \
     phone_system hold_on_new_code @blue_tick_asked_at @blue_tick_at @blue_tick_refused_at \
     username_reserved @username_changed_at @username_locked_until @pin_set_at storage fast",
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
        /// The same for the calls of customers.
        pub calls_in_stopped_until: Option<i64>,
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
        pub blue_tick_at: Option<i64>,
        /// When Meta last said no to it.
        pub blue_tick_refused_at: Option<i64>,
        /// Usernames Meta keeps free for it.
        pub username_reserved: Vec<String>,
        /// The last change of the username that counted, and until when Meta takes no other.
        pub username_changed_at: Option<i64>,
        pub username_locked_until: Option<i64>,
        pub pin_set_at: Option<i64>,
        pub storage: Option<String>,
        /// Meta lets it send 1,000 messages a second.
        pub fast: bool,
    }
}

kept! {
    "whatsapp.accounts",
    "id = {}",
    "id business_id business !connected_at @verified_at currency country \
     @templates_stopped_until templates_stopped_why @stopped_until stopped_why @locked_at \
     @review_asked_at templates_most @templates_copied_at templates_copying pays_by money_left @money_at \
     @no_card_at @card_failed_at problem @without_template_told_at \
     @without_template_warned_at @without_template_stopped_until \
     @offer_terms_at offers catalog details",
    /// The business's account at Meta. It has no `Debug`, because of the business's details.
    pub struct WhatsAppAccount {
        /// Meta's own ids of the account and of the business.
        pub id: String,
        pub business_id: Option<String>,
        pub business: String,
        pub connected_at: i64,
        pub verified_at: Option<i64>,
        pub currency: Option<String>,
        pub country: Option<String>,
        /// While Meta holds back only templates, or everything.
        pub templates_stopped_until: Option<i64>,
        pub templates_stopped_why: Option<String>,
        pub stopped_until: Option<i64>,
        pub stopped_why: Option<String>,
        pub locked_at: Option<i64>,
        /// When somebody asked Meta to look at that again.
        pub review_asked_at: Option<i64>,
        pub templates_most: Option<i32>,
        /// When Blank's copy of the templates was last whole, and how many have come in
        /// while it is made.
        pub templates_copied_at: Option<i64>,
        pub templates_copying: Option<i32>,
        /// `card`, `money added` or `credit`, and the money left in its smallest unit.
        pub pays_by: Option<String>,
        pub money_left: Option<i64>,
        pub money_at: Option<i64>,
        /// Since when Meta has nothing to charge, or couldn't charge what it has.
        pub no_card_at: Option<i64>,
        pub card_failed_at: Option<i64>,
        /// What Meta says is wrong, in its own words.
        pub problem: Option<String>,
        /// When Meta last said something about writing without a template, when it warned, and
        /// until when it doesn't allow it. The largest number when it never will again.
        pub without_template_told_at: Option<i64>,
        pub without_template_warned_at: Option<i64>,
        pub without_template_stopped_until: Option<i64>,
        pub offer_terms_at: Option<i64>,
        pub offers: StoredObject,
        pub catalog: Option<StoredObject>,
        pub details: Option<StoredObject>,
    }
}

impl Database {
    /// The connected numbers that are seen, the first connected first.
    pub fn whatsapp_numbers(
        &self,
        by: WhatsAppBy,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppNumber>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.numbers t ORDER BY t.connected_at, t.name",
                    select("t", WhatsAppNumber::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the WhatsApp numbers")
            })
            .await
        })
    }

    /// The account at Meta, once one is connected.
    pub fn whatsapp_account(
        &self,
        by: WhatsAppBy,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppAccount>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.accounts t ORDER BY t.connected_at LIMIT 1",
                    select("t", WhatsAppAccount::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_optional(&mut *conn)
                    .await
                    .context("read the WhatsApp account")
            })
            .await
        })
    }
}
