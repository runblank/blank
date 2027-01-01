//! Why something can't be done in a WhatsApp group.

use crate::{
    Clock, Refusal,
    rules::{groups::NOT_SQUARE, text::thousands},
};

pub fn closed(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    Refusal::new(format!(
        "WhatsApp closed this group on {at}. Nobody can write in it anymore."
    ))
    .next("a new group, or each person's own chat")
}

pub fn deleted(at: i64, clock: &Clock) -> Refusal {
    let at = clock.date(at);
    Refusal::new(format!(
        "You deleted this group on {at}. Nobody can write in it anymore."
    ))
    .next("a new group, or each person's own chat")
}

/// Nobody in the group wrote for 24 hours.
pub fn only_a_template(people: u64) -> Refusal {
    let people = thousands(people);
    Refusal::new(format!(
        "Nobody has written in this group in the last 24 hours. Until someone does, you can only \
         send a template, and Meta charges for each of the {people} people."
    ))
    .next("send_template")
}

pub fn nobody_joined() -> Refusal {
    Refusal::new("Nobody has joined yet. Send the link first.").next("send_group_link")
}

pub fn number_has_none() -> Refusal {
    Refusal::at(
        "number",
        "Meta allows groups only for a number with the blue tick that is only in Blank.",
    )
    .next("ask_blue_tick")
}

pub fn full() -> Refusal {
    Refusal::new("The group is full. Remove someone first.")
        .next("change_members with remove, if the owner says who")
}

/// The link goes to more people than there is room for.
pub fn places_left(places: usize) -> Refusal {
    let places = match places {
        1 => "1 place is".to_string(),
        places => format!("{places} places are"),
    };
    Refusal::new(format!("Only {places} left, so not everyone can join."))
}

/// The template that carries the link isn't approved yet.
pub fn link_in_review(number: &str) -> Refusal {
    Refusal::new(format!(
        "Meta is still checking the template that carries the link, which can take up to 24 \
         hours. Until then, you can only send it to people who wrote to {number} in the last 24 \
         hours."
    ))
    .next("only those people, or wait")
}

pub fn was_removed() -> Refusal {
    Refusal::new("Someone who was removed can't join by link again.")
        .next("nothing: tell the person")
}

pub fn terms_not_accepted() -> Refusal {
    Refusal::new("Meta can't add them until they accept WhatsApp's new terms.")
        .next("tell them in their own chat")
}

/// Why Meta didn't do something with a group, by its number for that, when Blank has words for
/// it.
pub fn of_meta(number: i64) -> Option<Refusal> {
    Some(match number {
        131_203 => terms_not_accepted(),
        131_204 => full(),
        131_209 => Refusal::at("photo", NOT_SQUARE),
        131_215 => number_has_none(),
        _ => return None,
    })
}
