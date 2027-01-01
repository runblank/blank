//! The values a template takes when it is sent: what each one is called, and what is wrong with it.
//!
//! A value of the message has the name of its variable, such as `1` or `first_name`. The others
//! are `header.1`, `button.0` and the names of what only a special kind takes, such as `ends`.

use std::collections::BTreeMap;

use crate::{
    ButtonKind, Clock, Header, Money, OrderState, Refusal, Template, TemplateKind, ValueFrom,
    rules::{
        EMPTY,
        address::is_email,
        place::{NOT_A_PLACE, read_place},
        selling::{LONGEST_ITEM, wrong_order},
        template::{LONGEST_CODE, LONGEST_OFFER_CODE},
        text::{too_long, variables, written},
    },
};

/// How long the place and the address of a booking may be.
const LONGEST_PLACE: usize = 100;
const LONGEST_EMAIL: usize = 254;

/// A campaign that would ask everybody to pay for the same order.
const ONE_ORDER_FOR_ALL: &str = "Every customer needs their own order number. Choose a column.";

/// For an agent, whatever is wrong with a value.
const RIGHT: &str = "the right value";

/// What a value has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Text,
    /// A day and a time like `2027-01-31 20:00`. The form has a field for each, and this is what
    /// it calls the one for the time.
    Moment(&'static str),
    /// A time on the day another value already has, written the same way.
    SameDay,
    Phone,
    Email,
    /// A link from Google Maps, or a latitude and longitude.
    Place,
    Amount,
    Quantity,
    OrderNumber,
    /// The name of a payment account.
    Account,
    /// One of the states of an order, by its name.
    State,
    /// The code of one product.
    Product,
    /// Codes with commas between them.
    Products,
    /// Sections of products, as `write_sections` has them.
    Sections,
}

/// One value that a template takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub key: String,
    /// What the form calls it.
    pub label: String,
    pub takes: Takes,
    /// What stands in the field at first. Empty when the form has to find something itself.
    pub sample: String,
    pub optional: bool,
    pub most: Option<usize>,
}

impl Slot {
    fn new(key: impl Into<String>, label: impl Into<String>, takes: Takes) -> Slot {
        Slot {
            key: key.into(),
            label: label.into(),
            takes,
            sample: String::new(),
            optional: false,
            most: None,
        }
    }

    fn sample(self, sample: impl Into<String>) -> Slot {
        let sample = sample.into();
        Slot { sample, ..self }
    }

    fn most(self, most: usize) -> Slot {
        let most = Some(most);
        Slot { most, ..self }
    }

    fn optional(self) -> Slot {
        let optional = true;
        Slot { optional, ..self }
    }
}

/// Every value a template takes, in the order the form asks for them.
pub fn slots(template: &Template) -> Vec<Slot> {
    let sample = |samples: &BTreeMap<String, String>, name: &str| {
        samples.get(name).cloned().unwrap_or_default()
    };
    let in_header = match &template.header {
        Header::Text { text } => variables(text),
        _ => Vec::new(),
    };
    let place = match &template.header {
        Header::Location { .. } => place_at_the_top().into(),
        _ => Vec::new(),
    };
    let before = if in_header.is_empty() { "" } else { "Body " };
    let mut slots: Vec<Slot> = in_header
        .iter()
        .map(|name| {
            let label = format!("Header {}", written(name));
            Slot::new(format!("header.{name}"), label, Takes::Text)
                .sample(sample(&template.header_samples, name))
        })
        .chain(place)
        .collect();
    slots.extend(variables(&template.body).iter().map(|name| {
        let label = format!("{before}{}", written(name));
        Slot::new(name, label, Takes::Text).sample(sample(&template.samples, name))
    }));
    for (place, button) in template.buttons.iter().enumerate() {
        match button.kind {
            ButtonKind::Website if button.dynamic => {
                slots.push(address(place, &button.value, &button.sample));
            }
            ButtonKind::CopyCode => slots.push(
                Slot::new("code", "Offer code", Takes::Text)
                    .sample(&button.value)
                    .most(LONGEST_CODE),
            ),
            _ => {}
        }
    }
    slots.extend(slots_of(&template.kind));
    slots
}

/// The place at the top of a message, which is given each time it is sent.
fn place_at_the_top() -> [Slot; 3] {
    let label = "Google Maps link, or latitude and longitude";
    [
        Slot::new("header.place", label, Takes::Place),
        Slot::new("header.name", "Name of the place", Takes::Text),
        Slot::new("header.address", "Address", Takes::Text),
    ]
}

/// The part of an address that differs for each person.
fn address(place: usize, fixed: &str, sample: &str) -> Slot {
    let label = format!("Website URL {}", written("1"));
    Slot::new(format!("button.{place}"), label, Takes::Text)
        .sample(sample.strip_prefix(fixed).unwrap_or_default())
}

/// The values that only a special kind takes.
fn slots_of(kind: &TemplateKind) -> Vec<Slot> {
    let order = || Slot::new("order", "Order number", Takes::OrderNumber);
    let costs = || {
        [
            Slot::new("tax", "Tax", Takes::Amount).sample("0"),
            Slot::new("delivery", "Delivery", Takes::Amount)
                .sample("0")
                .optional(),
            Slot::new("through", "Paid through", Takes::Account),
        ]
    };
    match kind {
        TemplateKind::LimitedOffer(offer) => {
            let mut slots = Vec::new();
            if offer.shows_end {
                slots.push(Slot::new("ends", "Offer ends on", Takes::Moment("At")));
            }
            slots.push(
                Slot::new("code", "Offer code", Takes::Text)
                    .sample(&offer.code)
                    .most(LONGEST_OFFER_CODE),
            );
            if offer.dynamic {
                slots.push(address(0, &offer.address, &offer.sample));
            }
            slots
        }
        TemplateKind::Booking(_) => vec![
            Slot::new("starts", "Date", Takes::Moment("Starts at")),
            Slot::new("ends", "Ends at", Takes::SameDay).optional(),
            Slot::new("place", "Place", Takes::Text)
                .most(LONGEST_PLACE)
                .optional(),
            Slot::new("phone", "Phone number", Takes::Phone).optional(),
            Slot::new("email", "Email", Takes::Email)
                .most(LONGEST_EMAIL)
                .optional(),
        ],
        TemplateKind::Catalog => vec![Slot::new("product", "Picture", Takes::Product)],
        TemplateKind::OneProduct => vec![Slot::new("product", "Product", Takes::Product)],
        TemplateKind::SeveralProducts => vec![Slot::new("products", "Products", Takes::Sections)],
        TemplateKind::ProductCarousel(_) => {
            vec![Slot::new("products", "Products", Takes::Products)]
        }
        TemplateKind::CheckoutButton { .. } => [
            Slot::new("product", "Product", Takes::Product),
            Slot::new("quantity", "Quantity", Takes::Quantity).sample("1"),
            order(),
        ]
        .into_iter()
        .chain(costs())
        .collect(),
        TemplateKind::OrderDetails => [
            order(),
            Slot::new("item", "What it is for", Takes::Text).most(LONGEST_ITEM),
            Slot::new("amount", "Amount", Takes::Amount),
        ]
        .into_iter()
        .chain(costs())
        .collect(),
        TemplateKind::OrderStatus => vec![order(), Slot::new("status", "Status", Takes::State)],
        _ => Vec::new(),
    }
}

/// When a template goes out, and by which clock and in which currency its values are read.
#[derive(Clone, Debug)]
pub struct Sending<'a> {
    /// In seconds since 1970 (UTC).
    pub at: i64,
    pub clock: &'a Clock,
    pub currency: &'a str,
}

/// Everything wrong with the values of a template. Whether the products in them can be bought is
/// left to whoever has the catalog: `codes` says which ones they are.
pub fn check(
    template: &Template,
    values: &BTreeMap<String, String>,
    sending: &Sending,
) -> Vec<Refusal> {
    let value = |key: &str| values.get(key).map_or("", |value| value.trim());
    let mut wrong = Vec::new();
    for slot in slots(template) {
        let (at, value) = (format!("values.{}", slot.key), value(&slot.key));
        if value.is_empty() {
            let why = match slot.takes {
                Takes::Moment(_) => "Choose a date.",
                _ => EMPTY,
            };
            if !slot.optional {
                wrong.push(Refusal::empty(at, why).next(RIGHT));
            }
            continue;
        }
        if !on_one_line(value) {
            let why = "This can't have line breaks, tabs or more than 4 spaces in a row.";
            wrong.push(Refusal::at(at, why).next(RIGHT));
            continue;
        }
        let of_type = template.ready_types.get(&slot.key);
        if let Some(why) = of_type.and_then(|kind| wrong_ready(kind, value)) {
            wrong.push(Refusal::at(at, why).next(RIGHT));
        } else if let Some(why) = wrong_value(slot.takes, value, &template.kind, sending) {
            let right = match slot.takes {
                Takes::State => OrderState::ALL.map(OrderState::name).join(" or "),
                _ => RIGHT.to_string(),
            };
            wrong.push(Refusal::at(at, why).next(right));
        } else if let Some(most) = slot.most {
            wrong.extend(too_long(&at, value, most));
        }
    }
    if let TemplateKind::Booking(booking) = &template.kind
        && booking.join.trim().is_empty()
        && value("place").is_empty()
        && value("phone").is_empty()
    {
        let why = "Enter a place or a phone number. Meta needs at least one.";
        wrong.push(Refusal::empty("values.place", why));
    }
    let moment = |key| sending.clock.read(value(key));
    if let (TemplateKind::Booking(_), Some(starts), Some(ends)) =
        (&template.kind, moment("starts"), moment("ends"))
        // One that has passed is said already.
        && ends > sending.at
        && ends <= starts
    {
        let why = "This has to be after the start.";
        wrong.push(Refusal::at("values.ends", why).next(RIGHT));
    }
    wrong
}

/// The same for a campaign, by the moment it goes out. What comes from a column is another value
/// for each person, so it is checked when that person's message goes out.
pub fn check_campaign(
    template: &Template,
    values: &BTreeMap<String, ValueFrom>,
    sending: &Sending,
) -> Vec<Refusal> {
    let given = values.iter().map(|(key, value)| match value {
        ValueFrom::Text(text) => (key.clone(), text.clone()),
        // Something stands there, and that is all that is known.
        ValueFrom::Column(_) => (key.clone(), "-".to_string()),
    });
    let mut wrong = check(template, &given.collect(), sending);
    wrong.retain(|no| {
        let key = no.at.as_deref().and_then(|at| at.strip_prefix("values."));
        !key.is_some_and(|key| matches!(values.get(key), Some(ValueFrom::Column(_))))
    });
    if asks_for_payment(&template.kind)
        && let Some(ValueFrom::Text(order)) = values.get("order")
        && !order.trim().is_empty()
    {
        let at = "values.order";
        wrong.retain(|no| no.at.as_deref() != Some(at));
        wrong.push(Refusal::at(at, ONE_ORDER_FOR_ALL).next(RIGHT));
    }
    wrong
}

/// Whether a template asks for the payment of an order. Each order can only be asked for once.
fn asks_for_payment(kind: &TemplateKind) -> bool {
    matches!(
        kind,
        TemplateKind::OrderDetails | TemplateKind::CheckoutButton { .. }
    )
}

/// Meta takes nothing else inside a template.
fn on_one_line(value: &str) -> bool {
    !value.contains(['\n', '\r', '\t']) && !value.contains("     ")
}

fn wrong_value(
    takes: Takes,
    value: &str,
    kind: &TemplateKind,
    sending: &Sending,
) -> Option<String> {
    let why = match takes {
        Takes::Moment(_) | Takes::SameDay => match sending.clock.read(value) {
            None => "Choose a date.",
            Some(at) if at > sending.at => return None,
            Some(_) if matches!(kind, TemplateKind::Booking(_)) => {
                "This date will have passed when the message goes out."
            }
            Some(_) => "The offer ends before the message goes out.",
        },
        Takes::Phone if !is_number_to_call(value, 7) => "This isn't a phone number.",
        Takes::Place if read_place(value).is_none() => NOT_A_PLACE,
        Takes::Email if !is_email(value) => "This isn't an email address.",
        Takes::Amount if Money::read(value, sending.currency).is_none() => {
            "Enter an amount, like ₹18,400."
        }
        Takes::Quantity if !is_quantity(value) => "A whole number, 1 or more.",
        Takes::OrderNumber => return wrong_order(value).map(|refusal| refusal.why),
        Takes::State if !OrderState::ALL.iter().any(|state| state.name() == value) => EMPTY,
        _ => return None,
    };
    Some(why.to_string())
}

fn is_quantity(value: &str) -> bool {
    !value.starts_with('0') && value.len() <= 7 && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Digits with spaces, dashes and round brackets between them, and a plus before them.
fn is_number_to_call(value: &str, least: usize) -> bool {
    let rest = value.strip_prefix('+').unwrap_or(value);
    (least..=20).contains(&rest.chars().count())
        && rest.chars().all(|letter| {
            letter.is_ascii_digit() || letter.is_whitespace() || "()-".contains(letter)
        })
}

/// What is wrong with a value of a ready template. Meta says for each what it takes, such as
/// `AMOUNT`, and doesn't send anything else.
pub fn wrong_ready(kind: &str, value: &str) -> Option<&'static str> {
    let has_digit = value.contains(|letter: char| letter.is_ascii_digit());
    let (fine, why) = match kind {
        "AMOUNT" => (
            is_ready_amount(value),
            "This has to be an amount, like ₹18,400.",
        ),
        "DATE" => (
            has_digit
                && (6..=30).contains(&value.chars().count())
                && value.chars().all(|letter| {
                    letter.is_alphanumeric() || letter.is_whitespace() || ".,/-".contains(letter)
                }),
            "This has to be a date, like January 5, 2027.",
        ),
        "PHONE NUMBER" => (
            is_number_to_call(value, 6),
            "This has to be a phone number.",
        ),
        "EMAIL" => (is_email(value), "This has to be an email address."),
        "NUMBER" => (
            value.bytes().all(|byte| byte.is_ascii_digit()),
            "This has to be a number with no spaces.",
        ),
        _ => return None,
    };
    (!fine).then_some(why)
}

/// Digits with points and commas, and up to four letters or signs of a currency on either side.
fn is_ready_amount(value: &str) -> bool {
    let is_digit = |letter: char| letter.is_ascii_digit() || matches!(letter, '.' | ',');
    let (Some(first), Some(last)) = (
        value.find(|letter: char| letter.is_ascii_digit()),
        value.rfind(is_digit),
    ) else {
        return false;
    };
    let (before, after) = (&value[..first], &value[last + 1..]);
    let is_short = |sign: &str| sign.chars().count() <= 4 && !sign.contains(char::is_whitespace);
    is_short(before.trim_end())
        && is_short(after.trim_start())
        && after
            .trim_start()
            .chars()
            .all(|letter| letter.is_ascii_alphabetic() || "₹$€£".contains(letter))
        && value[first..=last].chars().all(is_digit)
}

/// The codes of the products in the values, each with the key of the value it stands in.
pub fn codes(template: &Template, values: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for slot in slots(template) {
        let value = values.get(&slot.key).map_or("", |value| value.trim());
        let codes = match slot.takes {
            Takes::Product => vec![value.to_string()],
            Takes::Products => split(value, ','),
            Takes::Sections => read_sections(value)
                .into_iter()
                .flat_map(|(_, codes)| codes)
                .collect(),
            _ => continue,
        };
        let codes = codes.into_iter().filter(|code| !code.is_empty());
        found.extend(codes.map(|code| (slot.key.clone(), code)));
    }
    found
}

/// Reads sections of products from `Shelves:A1,A2;Pots:B7`.
pub fn read_sections(written: &str) -> Vec<(String, Vec<String>)> {
    split(written, ';')
        .iter()
        .filter_map(|section| section.split_once(':'))
        .map(|(title, codes)| (title.trim().to_string(), split(codes, ',')))
        .collect()
}

/// Writes sections of products as one value. A title loses its colons and semicolons.
pub fn write_sections(sections: &[(String, Vec<String>)]) -> String {
    let sections: Vec<String> = sections
        .iter()
        .map(|(title, codes)| format!("{}:{}", title.replace([':', ';'], " "), codes.join(",")))
        .collect();
    sections.join(";")
}

fn split(written: &str, at: char) -> Vec<String> {
    let parts = written.split(at).map(str::trim);
    parts
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}
