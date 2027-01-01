//! The values a template takes when it is sent: what each one is called, and what is wrong with it.
//!
//! A value of the message has the name of its variable, such as `1` or `first_name`. The others
//! are `header.1`, `button.0` and the names of what only a special kind takes, such as `ends`.

use std::collections::BTreeMap;

use crate::{
    ButtonKind, Header, Template, TemplateKind,
    rules::{
        selling::LONGEST_ITEM,
        template::{LONGEST_CODE, LONGEST_OFFER_CODE},
        text::{variables, written},
    },
};

/// How long the place and the address of a booking may be.
const LONGEST_PLACE: usize = 100;
const LONGEST_EMAIL: usize = 254;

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
    /// Codes in sections, such as `Shelves:A1,A2;Pots:B7`.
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
    let before = if in_header.is_empty() { "" } else { "Body " };
    let mut slots: Vec<Slot> = in_header
        .iter()
        .map(|name| {
            let label = format!("Header {}", written(name));
            Slot::new(format!("header.{name}"), label, Takes::Text)
                .sample(sample(&template.header_samples, name))
        })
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
