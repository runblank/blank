//! The username of a number, by which people find it without knowing the phone number.

use blank_db::WhatsAppNumber;
use blank_protocol::whatsapp::Usernames;

use crate::whatsapp::reading::ahead;

/// Meta gives usernames to numbers that can write to more people a day than this.
const MORE_THAN: i32 = 250;

/// What a number has, and what Meta lets it do.
pub(in crate::whatsapp) fn stands(number: &WhatsAppNumber) -> Usernames {
    Usernames {
        now: number.username.clone(),
        reserved: number.username_reserved.clone(),
        locked_until: ahead(number.username_locked_until),
        allowed: number.username.is_some()
            || number.people_a_day.is_none_or(|most| most > MORE_THAN),
    }
}
