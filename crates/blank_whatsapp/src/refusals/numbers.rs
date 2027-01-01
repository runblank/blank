//! Why something can't be set for a number now.

use crate::{Clock, Refusal};

const THAT_DAY: &str = "the same call on that day";

pub fn profile_on_the_phone() -> Refusal {
    Refusal::new("This number's profile is on the phone.")
        .next("tell the person to change it there")
}

pub fn on_a_phone() -> Refusal {
    Refusal::new("This number is on a phone, so Meta decides.").next("nothing")
}

pub fn username_taken() -> Refusal {
    Refusal::at("username", "Someone else has this username.")
        .next("one of the names the answer suggests")
}

/// The name belongs to a page on Facebook that may be the business's own.
pub fn username_on_facebook() -> Refusal {
    Refusal::at(
        "username",
        "This username is taken on Facebook or Instagram. If that account is yours, link it to \
         your business at Meta first.",
    )
    .next("tell the person")
}

/// The name belongs to an Instagram account of the business.
pub fn username_on_instagram(number: &str) -> Refusal {
    Refusal::at(
        "username",
        format!(
            "This username is on your Instagram account. Add the number of {number} to that \
             account first."
        ),
    )
    .next("tell the person")
}

/// Another number of the business has it.
pub fn username_on_number(other: &str) -> Refusal {
    Refusal::at("username", format!("You use this username for {other}."))
        .next("set_username without a username for that number first")
}

/// Why a username can't be had, from Meta's own number for it. Missing when Blank has no words
/// of its own, and then Meta's are all there is.
pub fn no_username(why: i64, number: &str) -> Option<Refusal> {
    match why {
        147_001 | 147_007 => Some(username_taken()),
        147_002 | 147_006 => Some(no_username_yet()),
        147_003 => Some(username_on_facebook()),
        147_004 => Some(username_on_instagram(number)),
        _ => None,
    }
}

pub fn no_username_yet() -> Refusal {
    Refusal::new(
        "You can have a username once Meta raises your limit of 250 people a day. It does that \
         after it verifies your business.",
    )
    .next("ask_person with verify business")
}

/// Both changes of 14 days are used up.
pub fn username_changed_twice(again_at: i64, clock: &Clock) -> Refusal {
    let again = clock.date(again_at);
    Refusal::new(format!(
        "Meta allows 2 changes in 14 days, and you've used both. You can change it again on \
         {again}."
    ))
    .next("the same call after that day")
}

/// Meta gives the blue tick only to a business it has verified.
pub fn not_verified() -> Refusal {
    Refusal::new("Business not verified yet").next("ask_person with verify business")
}

/// Meta looks at the website of a business before it gives the blue tick.
pub fn blue_tick_needs_website() -> Refusal {
    Refusal::new("Meta needs your website for this. Add it to the profile of this number first.")
        .next("save_number with the website in its profile")
}

/// Meta gives the blue tick only after 30 days.
pub fn blue_tick_too_early(since: i64, from: i64, clock: &Clock) -> Refusal {
    let (since, from) = (clock.date(since), clock.date(from));
    Refusal::new(format!(
        "On WhatsApp's business platform since {since}. Meta asks for 30 days, so you can ask on \
         {from}."
    ))
    .next(THAT_DAY)
}

pub fn blue_tick_refused(at: i64, again_at: i64, clock: &Clock) -> Refusal {
    let (at, again) = (clock.date(at), clock.date(again_at));
    Refusal::new(format!(
        "Meta said no on {at}. You can ask again on {again}."
    ))
    .next(THAT_DAY)
}

/// Meta hasn't answered yet.
pub fn blue_tick_asked(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    Refusal::new(format!("You asked on {at}. Meta hasn't answered yet.")).next("wait")
}

/// An ad that runs still uses the greeting.
pub fn greeting_in_use() -> Refusal {
    Refusal::new(
        "A running ad uses this greeting. You can change or delete it once the ad has stopped.",
    )
    .next("save it under another name, or wait until the ad has stopped")
}
