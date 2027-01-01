//! What the special kinds of template need: cards, offers, bookings and products.

use crate::{
    ButtonKind, Carousel, LimitedOffer, Refusal, Template, TemplateKind,
    rules::{
        address::{wrong_button_address, wrong_phone},
        emoji::has_emoji,
        files::FileRule,
        message::so_many_cards,
        text::{length, repeated, too_long},
    },
};

use super::{
    Known, LONGEST_BUTTON,
    buttons::{check_sample, check_text},
};

pub const FEWEST_CARDS: usize = 2;
pub const MOST_CARDS: usize = 10;
pub const LONGEST_CARD: usize = 160;
pub const LONGEST_CARD_BUTTON: usize = 25;
pub const LONGEST_OFFER: usize = 16;
pub const LONGEST_OFFER_CODE: usize = 15;
pub const LONGEST_NOTES: usize = 1024;
pub const MOST_NOTE_LINKS: usize = 3;
pub const MOST_APPS: usize = 5;
pub const MOST_QUICK_REPLIES: usize = 9;

/// A field whose value may be wrong: empty ones are told apart, because a form waits with them.
pub(super) fn push(at: &str, value: &str, why: Option<&str>, wrong: &mut Vec<Refusal>) {
    wrong.extend(why.map(|why| match value.trim() {
        "" => Refusal::empty(at, why),
        _ => Refusal::at(at, why),
    }));
}

pub(super) fn check(template: &Template, known: &Known, wrong: &mut Vec<Refusal>) {
    match &template.kind {
        TemplateKind::Carousel(carousel) => check_carousel(carousel, known, wrong),
        TemplateKind::LimitedOffer(offer) => check_offer(offer, wrong),
        TemplateKind::Booking(booking) => {
            for (at, address) in [("join", &booking.join), ("change", &booking.change)] {
                if !address.trim().is_empty() {
                    push(
                        &format!("kind.{at}"),
                        address,
                        wrong_button_address(address),
                        wrong,
                    );
                }
            }
            let notes = &booking.notes;
            let links = notes.matches("http://").count() + notes.matches("https://").count();
            if links > MOST_NOTE_LINKS {
                wrong.push(Refusal::at(
                    "kind.notes",
                    format!("Notes can have up to {MOST_NOTE_LINKS} links."),
                ));
            }
            wrong.extend(too_long("kind.notes", notes, LONGEST_NOTES));
        }
        TemplateKind::ProductCarousel(cards) if cards.website => {
            check_text("kind.label", &cards.label, LONGEST_CARD_BUTTON, wrong);
            let address = &cards.address;
            push(
                "kind.address",
                address,
                wrong_button_address(address),
                wrong,
            );
        }
        TemplateKind::CheckoutButton { quick_replies } => check_replies(quick_replies, wrong),
        _ => {}
    }
}

fn check_carousel(carousel: &Carousel, known: &Known, wrong: &mut Vec<Refusal>) {
    if !(FEWEST_CARDS..=MOST_CARDS).contains(&carousel.cards.len()) {
        wrong.push(Refusal::at("kind.cards", so_many_cards()));
    }
    let [first, _] = carousel.buttons;
    if first.is_none() {
        wrong.push(Refusal::at(
            "kind.buttons.0",
            "Choose the first button before the second.",
        ));
    }
    let rule = FileRule::card(carousel.video);
    for (place, card) in carousel.cards.iter().enumerate() {
        let at = |field: &str| format!("kind.cards.{place}.{field}");
        match &card.file {
            None => wrong.push(Refusal::empty(at("file"), rule.choose())),
            Some(file) => wrong.extend(rule.wrong(file).map(|why| Refusal::at(at("file"), why))),
        }
        if carousel.has_text && card.text.trim().is_empty() {
            wrong.push(Refusal::empty(
                at("text"),
                "Add text to every card, or to none.",
            ));
        }
        wrong.extend(too_long(&at("text"), &card.text, LONGEST_CARD));
        for (side, kind) in carousel.buttons.iter().enumerate() {
            let Some(kind) = kind else { continue };
            let label = at(&format!("labels.{side}"));
            let (value, field) = (&card.values[side], at(&format!("values.{side}")));
            check_text(&label, &card.labels[side], LONGEST_CARD_BUTTON, wrong);
            if side == 1
                && first.is_some()
                && !repeated(card.labels.iter().map(String::as_str)).is_empty()
            {
                wrong.push(Refusal::at(label, "Two buttons can't have the same text."));
            }
            let why = match kind {
                ButtonKind::Website => wrong_button_address(value),
                ButtonKind::PhoneNumber => wrong_phone(value, known.country_of(value, "")),
                _ => None,
            };
            push(&field, value, why, wrong);
        }
    }
}

fn check_offer(offer: &LimitedOffer, wrong: &mut Vec<Refusal>) {
    if offer.offer.trim().is_empty() {
        let why = format!("Enter the offer in up to {LONGEST_OFFER} characters.");
        wrong.push(Refusal::empty("kind.offer", why));
    }
    wrong.extend(too_long("kind.offer", &offer.offer, LONGEST_OFFER));
    if offer.code.trim().is_empty() {
        wrong.push(Refusal::empty("kind.code", "Enter a sample code."));
    }
    wrong.extend(too_long("kind.code", &offer.code, LONGEST_OFFER_CODE));
    check_text("kind.label", &offer.label, LONGEST_BUTTON, wrong);
    let address = offer.address.trim();
    match wrong_button_address(address) {
        None if offer.dynamic => check_sample("kind.sample", address, &offer.sample, wrong),
        why => push("kind.address", address, why, wrong),
    }
}

fn check_replies(replies: &[String], wrong: &mut Vec<Refusal>) {
    let at = "kind.quick_replies";
    if replies.iter().any(|reply| reply.trim().is_empty()) {
        wrong.push(Refusal::empty(at, "Enter the text of every quick reply."));
    }
    if !repeated(replies.iter().map(String::as_str)).is_empty() {
        wrong.push(Refusal::at(at, "Two buttons can't have the same text."));
    }
    if replies.iter().any(|reply| has_emoji(reply)) {
        wrong.push(Refusal::at(at, "Button text can't have emojis."));
    }
    let longest = replies.iter().max_by_key(|reply| length(reply));
    wrong.extend(longest.and_then(|reply| too_long(at, reply, LONGEST_CARD_BUTTON)));
}
