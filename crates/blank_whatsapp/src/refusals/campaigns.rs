//! Why a campaign can't be changed or go out now.

use crate::{Clock, Refusal};

pub fn no_list_with_phones() -> Refusal {
    Refusal::at(
        "audience",
        "None of your lists has a phone number column yet.",
    )
    .next("propose_change to add one, or moving data in")
}

/// Somebody was picked by hand who isn't in the list.
pub fn nobody_matches(list: &str, asked: &[String]) -> Refusal {
    let asked: Vec<String> = asked.iter().map(|asked| format!("\"{asked}\"")).collect();
    let why = format!("Nobody in {list} matches {}.", asked.join(", "));
    Refusal::at("audience", why).next("the name or the phone number as the list has it")
}

/// The template's offer is over before anybody gets it.
pub fn offer_ends_first() -> Refusal {
    Refusal::new("The offer ends before the message goes out.")
        .next("an earlier time or a later end")
}

pub fn template_paused(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date_and_time(at);
    Refusal::new(format!(
        "Meta paused the template on {at} because people reported it or didn't read it."
    ))
    .next("another template")
}

/// It is on its way, and only Meta's own choosing could still be stopped.
pub fn going_out() -> Refusal {
    Refusal::new("This campaign is going out. It can't be paused or stopped.")
        .next("tell the person")
}

pub fn rest_waits_for_template() -> Refusal {
    Refusal::new("You can send them once the template is active again.")
        .next("wait, or save_template with a better text")
}

pub fn nobody_waits() -> Refusal {
    Refusal::new("Nobody is waiting for this campaign.")
        .next("tell the person why the others didn't get it")
}

/// Meta opens campaigns where it chooses the people to one business after the other.
pub fn not_turned_on() -> Refusal {
    let why = "Meta hasn't turned this on for your business yet.";
    Refusal::at("meta_chooses", why).next("the same campaign without meta_chooses")
}
