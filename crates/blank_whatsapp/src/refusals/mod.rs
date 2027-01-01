//! Refusals that don't come from what somebody filled in but from how things stand: too late,
//! too early, stopped, used up. Each is one function that takes the moment and the name.
//!
//! What an agent can do instead is what fits most often. A function that knows something better
//! puts it in with `Refusal::next`.
//!
//! Times are in seconds since 1970 (UTC).

pub mod business;
pub mod campaigns;
pub mod chats;
pub mod groups;
pub mod numbers;
pub mod selling;
pub mod templates;

use crate::{Refusal, rules::text::thousands};

/// How many seconds the window after a customer's message is open, and how long an offer waits
/// that Meta held back.
pub const ONE_DAY: i64 = 24 * 3_600;

/// Something else has this name. What it is called with its article: `a link`.
pub fn name_taken(what: &str) -> Refusal {
    Refusal::at("name", format!("You already have {what} with this name.")).next("another name")
}

/// Mistakes keep a draft from going out.
pub fn to_fix(mistakes: usize, save_with: &str) -> Refusal {
    let why = format!("{} to fix", thousands(mistakes as u64));
    Refusal::new(why).next(format!("{save_with} with the mistakes fixed"))
}
