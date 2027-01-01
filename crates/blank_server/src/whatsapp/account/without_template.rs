//! Writing to somebody without a template although they haven't written for 24 hours. Meta
//! lets only large accounts do that, and only as long as what they write is no offer.

use blank_db::{WhatsAppAccount, WhatsAppNumber};

/// Meta trusts accounts that can write to this many people a day.
const TRUSTED_FROM: i32 = 100_000;

/// Whether a number may do that now.
pub(in crate::whatsapp) fn allowed(
    account: Option<&WhatsAppAccount>,
    number: &WhatsAppNumber,
    now: i64,
) -> bool {
    let over = |until: Option<i64>| until.is_none_or(|until| until <= now);
    number.people_a_day.is_none_or(|most| most >= TRUSTED_FROM)
        && account.is_some_and(|account| {
            over(account.without_template_stopped_until) && over(account.templates_stopped_until)
        })
}
