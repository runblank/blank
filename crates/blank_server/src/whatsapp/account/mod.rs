//! The account at Meta and its numbers: how they stand, and what can be set for them.

pub(super) mod blue_tick;
pub(super) mod look;
pub(super) mod paying;
pub(super) mod pin;
pub(super) mod review;
pub(super) mod storage;
pub(super) mod username;
pub(super) mod without_template;

use blank_db::WhatsAppNumber;
use blank_whatsapp::{Clock, Refusal, WhyLeft, refusals::business};

/// Why nothing can be done with a number that no longer works in Blank.
pub(super) fn disconnected(number: &WhatsAppNumber, clock: &Clock) -> Option<Refusal> {
    let why = WhyLeft::of(number.stopped_why.as_deref());
    (number.state == "disconnected")
        .then(|| business::disconnected(&number.name, number.state_at, why, clock))
}
