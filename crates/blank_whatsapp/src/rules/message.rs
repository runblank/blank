//! What Meta allows in an everyday message.

use crate::{
    Card, Content, Header, ListSection, ProductSection, Refusal,
    rules::{
        address::{FULL_ADDRESS, WITH_COUNTRY_CODE, is_full_address, is_phone},
        files::{Attached, FileRule},
        text::{repeated, too_long},
    },
};

pub const LONGEST_TEXT: usize = 4096;
/// The most characters beside a file or a button.
pub const LONGEST_BODY: usize = 1024;
pub const LONGEST_HEADER: usize = 60;
pub const LONGEST_FOOTER: usize = 60;
pub const LONGEST_BUTTON: usize = 20;
pub const LONGEST_FLOW_BUTTON: usize = 25;
pub const MOST_BUTTONS: usize = 3;
/// The title of a section, and the name of an option.
pub const LONGEST_OPTION: usize = 24;
pub const LONGEST_NOTE: usize = 72;
pub const MOST_OPTIONS: usize = 10;
pub const LONGEST_CARD: usize = 160;
pub const FEWEST_CARDS: usize = 2;
pub const MOST_CARDS: usize = 10;
pub const MOST_PRODUCTS: usize = 30;
pub const MOST_PRODUCT_SECTIONS: usize = 10;

/// Everything wrong with a message before it goes out. What only customers or Blank itself
/// write is never wrong, and a template has rules of its own.
pub fn check(content: &Content) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    match content {
        Content::Text { text } => check_text(text, LONGEST_TEXT, &mut wrong),
        Content::Photo { file, text }
        | Content::Video { file, text }
        | Content::Document { file, text } => {
            let attached = match content {
                Content::Photo { .. } => Attached::Photo,
                Content::Video { .. } => Attached::Video,
                _ => Attached::Document,
            };
            wrong.extend(attached.wrong("file", file));
            wrong.extend(too_long("text", text, LONGEST_BODY));
        }
        Content::Sticker { file } => wrong.extend(Attached::Sticker.wrong("file", file)),
        Content::Buttons {
            header,
            text,
            footer,
            buttons,
        } => {
            check_header(header, &mut wrong);
            check_text(text, LONGEST_BODY, &mut wrong);
            if !(1..=MOST_BUTTONS).contains(&buttons.len()) {
                wrong.push(Refusal::at(
                    "buttons",
                    format!("1 to {MOST_BUTTONS} answers they can tap, up to {LONGEST_BUTTON} characters each, all different."),
                ));
            }
            check_answers("buttons", buttons, &mut wrong);
            wrong.extend(too_long("footer", footer, LONGEST_FOOTER));
        }
        Content::List {
            header,
            text,
            footer,
            button,
            sections,
        } => {
            wrong.extend(too_long("header", header, LONGEST_HEADER));
            check_text(text, LONGEST_TEXT, &mut wrong);
            check_button("button", button, LONGEST_BUTTON, &mut wrong);
            check_options(sections, &mut wrong);
            wrong.extend(too_long("footer", footer, LONGEST_FOOTER));
        }
        Content::Link {
            header,
            text,
            footer,
            label,
            address,
        } => {
            check_header(header, &mut wrong);
            check_text(text, LONGEST_BODY, &mut wrong);
            check_button("label", label, LONGEST_BUTTON, &mut wrong);
            check_address("address", address, &mut wrong);
            wrong.extend(too_long("footer", footer, LONGEST_FOOTER));
        }
        Content::CallButton { text, label, .. } => {
            check_text(text, LONGEST_BODY, &mut wrong);
            check_button("label", label, LONGEST_BUTTON, &mut wrong);
        }
        Content::Cards { text, cards } => {
            check_text(text, LONGEST_BODY, &mut wrong);
            check_cards(cards, &mut wrong);
        }
        Content::Contact(contact) => {
            if contact.name.trim().is_empty() {
                wrong.push(Refusal::empty("name", "Enter a name."));
            }
            if contact.phone.trim().is_empty() {
                wrong.push(Refusal::empty("phone", WITH_COUNTRY_CODE));
            } else if !is_phone(&contact.phone) {
                wrong.push(Refusal::at("phone", WITH_COUNTRY_CODE));
            }
        }
        Content::AskFor { text, .. } | Content::GroupLink { text, .. } => {
            check_text(text, LONGEST_BODY, &mut wrong);
        }
        Content::Flow { text, label, flow } => {
            check_text(text, LONGEST_BODY, &mut wrong);
            check_button("label", label, LONGEST_FLOW_BUTTON, &mut wrong);
            if flow.trim().is_empty() {
                wrong.push(Refusal::empty("flow", "Choose a flow."));
            }
        }
        Content::Product { text, footer, .. } => {
            wrong.extend(too_long("text", text, LONGEST_BODY));
            wrong.extend(too_long("footer", footer, LONGEST_FOOTER));
        }
        Content::Products {
            header,
            text,
            footer,
            sections,
        } => {
            if header.trim().is_empty() {
                wrong.push(Refusal::empty("header", "Enter the header text."));
            }
            wrong.extend(too_long("header", header, LONGEST_HEADER));
            check_text(text, LONGEST_BODY, &mut wrong);
            check_products(sections, &mut wrong);
            wrong.extend(too_long("footer", footer, LONGEST_FOOTER));
        }
        Content::ProductCards { text, products } => {
            check_text(text, LONGEST_BODY, &mut wrong);
            if products.len() < FEWEST_CARDS {
                let why = format!("Choose at least {FEWEST_CARDS} products.");
                wrong.push(Refusal::at("products", why));
            } else if products.len() > MOST_CARDS {
                let why = format!("{} of {MOST_CARDS} products", products.len());
                wrong.push(Refusal::at("products", why));
            }
        }
        Content::Catalog { text, footer, .. } => {
            check_text(text, LONGEST_BODY, &mut wrong);
            wrong.extend(too_long("footer", footer, LONGEST_FOOTER));
        }
        _ => {}
    }
    wrong
}

fn check_text(text: &str, most: usize, wrong: &mut Vec<Refusal>) {
    if text.trim().is_empty() {
        wrong.push(Refusal::empty("text", "Enter the message."));
    }
    wrong.extend(too_long("text", text, most));
}

fn check_button(at: &str, text: &str, most: usize, wrong: &mut Vec<Refusal>) {
    if text.trim().is_empty() {
        wrong.push(Refusal::empty(at, "Enter the button text."));
    }
    wrong.extend(too_long(at, text, most));
}

fn check_answers(at: &str, answers: &[String], wrong: &mut Vec<Refusal>) {
    for (place, answer) in answers.iter().enumerate() {
        check_button(&format!("{at}.{place}"), answer, LONGEST_BUTTON, wrong);
    }
    for place in repeated(answers.iter().map(String::as_str)) {
        let why = "Two buttons can't have the same text.";
        wrong.push(Refusal::at(format!("{at}.{place}"), why));
    }
}

fn check_address(at: &str, address: &str, wrong: &mut Vec<Refusal>) {
    if address.trim().is_empty() {
        wrong.push(Refusal::empty(at, FULL_ADDRESS));
    } else if !is_full_address(address) {
        wrong.push(Refusal::at(at, FULL_ADDRESS));
    }
}

fn check_header(header: &Header, wrong: &mut Vec<Refusal>) {
    if let Header::Text { text } = header {
        if text.trim().is_empty() {
            wrong.push(Refusal::empty("header.text", "Enter the header text."));
        }
        wrong.extend(too_long("header.text", text, LONGEST_HEADER));
        return;
    }
    let attached = match header {
        Header::Image { .. } => Attached::Photo,
        Header::Video { .. } | Header::Gif { .. } => Attached::Video,
        Header::Document { .. } => Attached::Document,
        Header::None | Header::Text { .. } | Header::Location { .. } => return,
    };
    match header.file() {
        Some(file) => wrong.extend(attached.wrong("header.file", file)),
        None => wrong.extend(
            FileRule::header(header).map(|rule| Refusal::empty("header.file", rule.choose())),
        ),
    }
}

/// With more than one section, each needs a title.
fn check_title(place: usize, title: &str, sections: usize, wrong: &mut Vec<Refusal>) {
    let at = format!("sections.{place}.title");
    wrong.extend(too_long(&at, title, LONGEST_OPTION));
    if sections > 1 && title.trim().is_empty() {
        let why = "Give every section a title when there's more than one.";
        wrong.push(Refusal::at(at, why));
    }
}

fn check_options(sections: &[ListSection], wrong: &mut Vec<Refusal>) {
    let options: usize = sections.iter().map(|section| section.options.len()).sum();
    if !(1..=MOST_OPTIONS).contains(&options) {
        let why = format!("Up to {MOST_OPTIONS} options behind one button.");
        wrong.push(Refusal::at("sections", why));
    }
    for (place, section) in sections.iter().enumerate() {
        check_title(place, &section.title, sections.len(), wrong);
        for (option, row) in section.options.iter().enumerate() {
            let at = |field: &str| format!("sections.{place}.options.{option}.{field}");
            if row.name.trim().is_empty() {
                wrong.push(Refusal::empty(at("name"), "Fill in every option."));
            }
            wrong.extend(too_long(&at("name"), &row.name, LONGEST_OPTION));
            wrong.extend(too_long(&at("note"), &row.note, LONGEST_NOTE));
        }
    }
}

fn check_products(sections: &[ProductSection], wrong: &mut Vec<Refusal>) {
    for (place, section) in sections.iter().enumerate() {
        check_title(place, &section.title, sections.len(), wrong);
    }
    let products: usize = sections.iter().map(|section| section.products.len()).sum();
    if !(1..=MOST_PRODUCTS).contains(&products) {
        wrong.push(Refusal::at(
            "sections",
            format!("{products} of {MOST_PRODUCTS} products"),
        ));
    }
}

/// Cards slide past each other, so one alone is none.
pub fn so_many_cards() -> String {
    format!(
        "{FEWEST_CARDS} to {MOST_CARDS} cards, each with a picture and the same kind of button."
    )
}

pub fn card_not_finished(place: usize) -> String {
    let number = place + 1;
    format!("Card {number} isn't finished. Every card needs a picture and the same buttons.")
}

/// A card that isn't finished is named as a whole, because a form shows one card at a time.
fn check_cards(cards: &[Card], wrong: &mut Vec<Refusal>) {
    if !(FEWEST_CARDS..=MOST_CARDS).contains(&cards.len()) {
        wrong.push(Refusal::at("cards", so_many_cards()));
    }
    let answers = cards.first().map_or(0, |card| card.answers.len());
    for (place, card) in cards.iter().enumerate() {
        let at = |field: &str| format!("cards.{place}.{field}");
        wrong.extend(too_long(&at("text"), &card.text, LONGEST_CARD));
        let finished = if card.answers.is_empty() {
            wrong.extend(too_long(&at("label"), &card.label, LONGEST_BUTTON));
            if !card.address.trim().is_empty() {
                check_address(&at("address"), &card.address, wrong);
            }
            !card.label.trim().is_empty() && is_full_address(&card.address)
        } else {
            check_answers(&at("answers"), &card.answers, wrong);
            card.answers.iter().all(|answer| !answer.trim().is_empty())
        };
        match &card.file {
            Some(file) if Attached::of(&file.name) == Some(Attached::Video) => {
                wrong.extend(Attached::Video.wrong(&at("file"), file));
            }
            Some(file) => wrong.extend(Attached::Photo.wrong(&at("file"), file)),
            None => {}
        }
        if !finished || card.file.is_none() || card.answers.len() != answers {
            wrong.push(Refusal::at(
                format!("cards.{place}"),
                card_not_finished(place),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[track_caller]
    fn has(content: Value, at: &str, why: &str) {
        let wrong = check(&serde_json::from_value(content).unwrap());
        let found = wrong
            .iter()
            .any(|refusal| refusal.at.as_deref() == Some(at) && refusal.why.contains(why));
        assert!(found, "{at}: {why}, among {wrong:#?}");
    }

    #[track_caller]
    fn fine(content: Value) {
        assert_eq!(check(&serde_json::from_value(content).unwrap()), []);
    }

    fn file(name: &str, size: u64) -> Value {
        json!({ "name": name, "mime": "", "size": size })
    }

    #[test]
    fn texts_and_files() {
        fine(json!({ "kind": "text", "text": "x".repeat(4096) }));
        has(
            json!({ "kind": "text", "text": "x".repeat(4097) }),
            "text",
            "Up to 4,096 characters.",
        );
        fine(json!({ "kind": "video", "file": file("a.mp4", 16_000_000) }));
        has(
            json!({ "kind": "video", "file": file("a.mp4", 24_000_000) }),
            "file",
            "This video is 24 MB. Meta's limit for videos is 16 MB.",
        );
        has(
            json!({ "kind": "sticker", "file": file("a.webp", 620_000) }),
            "file",
            "This sticker is 0.6 MB.",
        );
        has(
            json!({ "kind": "document", "file": file("a.zip", 1) }),
            "file",
            "a.zip won't work here.",
        );
    }

    #[test]
    fn buttons_and_lists() {
        let buttons =
            |buttons: &[&str]| json!({ "kind": "buttons", "text": "a", "buttons": buttons });
        fine(buttons(&["Yes", "No"]));
        has(buttons(&["Yes", "yes "]), "buttons.1", "the same text");
        has(buttons(&["Yes", ""]), "buttons.1", "Enter the button text");
        has(buttons(&["a", "b", "c", "d"]), "buttons", "1 to 3 answers");

        let list = |title: &str, options: usize| {
            let options: Vec<Value> = (0..options)
                .map(|option| json!({ "name": option.to_string() }))
                .collect();
            json!({ "kind": "list", "text": "a", "button": "b", "sections": [
                { "title": title, "options": options },
                { "title": "Second", "options": [{ "name": "x" }] },
            ]})
        };
        fine(list("First", 9));
        has(list("First", 10), "sections", "Up to 10 options");
        has(list("", 1), "sections.0.title", "Give every section");
    }

    #[test]
    fn cards_links_and_contacts() {
        let card = |address: &str| {
            json!({
                "file": file("a.jpg", 1), "label": "Look", "address": address,
            })
        };
        let cards = |second: Value| {
            json!({
                "kind": "cards", "text": "a", "cards": [card("https://a.co"), second],
            })
        };
        fine(cards(card("https://a.co/x")));
        has(
            cards(card("a.co")),
            "cards.1.address",
            "Enter the full address",
        );
        has(
            cards(json!({ "file": file("a.jpg", 1), "answers": ["Yes"] })),
            "cards.1",
            "Card 2 isn't finished.",
        );
        has(
            json!({ "kind": "link", "text": "a", "label": "b", "address": "a.co" }),
            "address",
            "Enter the full address, starting with https://.",
        );
        has(
            json!({ "kind": "contact", "name": "Leo", "phone": "90000 12345" }),
            "phone",
            "country code",
        );
    }
}
