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

/// Nothing has this name. What it would be: `link`.
pub fn none_named(at: &str, what: &str) -> Refusal {
    Refusal::at(at, format!("There is no {what} with this name."))
}

/// Something else was named than what is offered.
pub fn one_of<T: ToString>(at: &str, offered: impl IntoIterator<Item = T>) -> Refusal {
    let offered: Vec<String> = offered.into_iter().map(|one| one.to_string()).collect();
    Refusal::at(at, format!("Choose one of these: {}.", offered.join(", ")))
}

/// Mistakes keep a draft from going out.
pub fn to_fix(mistakes: usize, save_with: &str) -> Refusal {
    let why = format!("{} to fix", thousands(mistakes as u64));
    Refusal::new(why).next(format!("{save_with} with the mistakes fixed"))
}

#[cfg(test)]
mod tests {
    use crate::Clock;

    #[test]
    fn moments_and_names_stand_in_the_words() {
        let clock = Clock::of(Some("Asia/Kolkata"));
        let at = |written: &str| clock.read(written).unwrap();
        let blocked = super::chats::blocked(at("2026-12-31 11:30"), "Service", &clock);
        assert_eq!(
            blocked.why,
            "You blocked them on December 31, 2026 at 11:30 am. They can't message or call \
             Service."
        );
        let (from, until) = (at("2026-12-31 09:40"), at("2026-12-31 12:40"));
        assert_eq!(
            super::templates::paused(from, until, &clock).why,
            "Meta paused this template on December 31, 2026 at 9:40 am because people reported \
             it or didn't read it. You can send it again on December 31, 2026 at 12:40 pm."
        );
        assert_eq!(
            super::business::card_needed(1_000, from, &clock).why,
            "You've used your 1,000 free replies for December 2026. Add a card at Meta to send \
             more."
        );
    }
}
