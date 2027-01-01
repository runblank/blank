//! Puts values into a template: the message as one person gets it.

use std::collections::BTreeMap;

use crate::{
    Booking, ButtonKind, Carousel, Header, Location, Money, OrderItem, OrderState, OrderStatus,
    PayButton, Payment, Product, ProductCarousel, ProductSection, SentBooking, SentButton,
    SentCard, SentSpecial, SentTemplate, Template, TemplateKind,
    rules::{
        place::{Place, read_place},
        text::replace_brackets,
        values::{Sending, read_sections},
    },
};

/// What has to be known to fill in a template, beside the values themselves.
#[derive(Clone)]
pub struct Found<'a> {
    pub sending: Sending<'a>,
    /// The products that `rules::values::codes` names, by their codes.
    pub products: &'a BTreeMap<String, Product>,
}

impl Template {
    /// The message with these values in it. They are checked before, by `rules::values`; what
    /// is missing all the same stays as it stands in the template.
    pub fn filled(&self, values: &BTreeMap<String, String>, found: &Found) -> SentTemplate {
        let values: BTreeMap<String, String> = values
            .iter()
            .map(|(key, value)| (key.clone(), on_one_line(value)))
            .collect();
        let values = Values(&values);
        SentTemplate {
            name: self.name.clone(),
            language: self.language.clone(),
            category: self.category,
            header: self.filled_header(&values),
            body: values.put_into(&self.body, ""),
            footer: self.footer.clone(),
            buttons: self.filled_buttons(&values),
            special: special(&self.kind, &values, found),
            values: values.0.clone(),
        }
    }

    fn filled_header(&self, values: &Values) -> Header {
        match &self.header {
            Header::Text { text } => Header::Text {
                text: values.put_into(text, "header."),
            },
            Header::Location { .. } => Header::Location {
                place: values.place(),
            },
            other => other.clone(),
        }
    }

    fn filled_buttons(&self, values: &Values) -> Vec<SentButton> {
        let button = |kind, text: &str, value: String| SentButton {
            kind,
            text: text.to_string(),
            value,
        };
        let code = |text: &str| button(ButtonKind::CopyCode, text, values.owned("1"));
        match &self.kind {
            TemplateKind::CopyCode => return vec![code(&self.code.button)],
            TemplateKind::OneTap(apps) | TemplateKind::ZeroTap(apps) => {
                return vec![code(&apps.label)];
            }
            TemplateKind::LimitedOffer(offer) => {
                let ends = if offer.dynamic {
                    values.of("button.0")
                } else {
                    ""
                };
                let address = format!("{}{ends}", offer.address);
                let copy = ButtonKind::CopyCode.own_text().unwrap_or_default();
                return vec![
                    button(ButtonKind::CopyCode, copy, values.owned("code")),
                    button(ButtonKind::Website, &offer.label, address),
                ];
            }
            TemplateKind::CheckoutButton { quick_replies } => {
                let replies = quick_replies.iter();
                return replies
                    .map(|reply| button(ButtonKind::Reply, reply, String::new()))
                    .collect();
            }
            _ => {}
        }
        let buttons = self.buttons.iter().enumerate();
        buttons
            .map(|(place, one)| {
                let value = match one.kind {
                    ButtonKind::CopyCode => values.owned("code"),
                    ButtonKind::Website if one.dynamic => {
                        format!("{}{}", one.value, values.of(&format!("button.{place}")))
                    }
                    _ => one.value.clone(),
                };
                button(one.kind, &one.text, value)
            })
            .collect()
    }
}

/// The values by their names.
struct Values<'a>(&'a BTreeMap<String, String>);

impl Values<'_> {
    fn of(&self, key: &str) -> &str {
        self.0.get(key).map_or("", String::as_str)
    }

    fn owned(&self, key: &str) -> String {
        self.of(key).to_string()
    }

    /// A text with its variables filled in. Those of a header have their place before the name.
    fn put_into(&self, text: &str, before: &str) -> String {
        replace_brackets(text, |name| {
            let value = self.0.get(&format!("{before}{name}"));
            value.map_or_else(|| crate::rules::text::written(name), String::clone)
        })
    }

    fn place(&self) -> Option<Location> {
        let Some(Place::Point(latitude, longitude)) = read_place(self.of("header.place")) else {
            return None;
        };
        Some(Location {
            name: self.owned("header.name"),
            address: self.owned("header.address"),
            latitude,
            longitude,
        })
    }

    fn amount(&self, key: &str, currency: &str) -> i64 {
        Money::read(self.of(key), currency).map_or(0, |money| money.amount)
    }
}

/// Meta takes no line breaks, no tabs and no more than four spaces in a row inside a value.
pub(crate) fn on_one_line(value: &str) -> String {
    let lines = value.split(['\n', '\r', '\t']).map(str::trim);
    let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    let mut value = lines.join(" ");
    while value.contains("     ") {
        value = value.replace("     ", " ");
    }
    value
}

/// What only a special kind shows.
fn special(kind: &TemplateKind, values: &Values, found: &Found) -> Option<SentSpecial> {
    let clock = found.sending.clock;
    let product = |code: &str| found.products.get(code.trim()).cloned();
    Some(match kind {
        TemplateKind::Carousel(carousel) => SentSpecial::Carousel {
            cards: cards(carousel),
        },
        TemplateKind::LimitedOffer(offer) => SentSpecial::LimitedOffer {
            offer: offer.offer.clone(),
            code: values.owned("code"),
            ends: clock.read(values.of("ends")).filter(|_| offer.shows_end),
        },
        TemplateKind::Booking(booking) => SentSpecial::Booking(SentBooking {
            starts: clock.read(values.of("starts"))?,
            ends: clock.read(values.of("ends")),
            place: values.owned("place"),
            phone: values.owned("phone"),
            email: values.owned("email"),
            ..of_booking(booking)
        }),
        TemplateKind::Catalog => SentSpecial::Catalog {
            product: product(values.of("product")),
        },
        TemplateKind::OneProduct => SentSpecial::Product {
            product: product(values.of("product"))?,
        },
        TemplateKind::SeveralProducts => {
            let sections = read_sections(values.of("products")).into_iter();
            let sections = sections.map(|(title, codes)| ProductSection {
                title,
                products: codes.iter().filter_map(|code| product(code)).collect(),
            });
            SentSpecial::Products {
                sections: sections.collect(),
            }
        }
        TemplateKind::ProductCarousel(ProductCarousel { website, label, .. }) => {
            let codes = values.of("products").split(',');
            SentSpecial::ProductCards {
                products: codes.filter_map(product).collect(),
                label: website.then(|| label.clone()),
            }
        }
        TemplateKind::CheckoutButton { .. } => {
            let product = product(values.of("product"))?;
            let item = OrderItem {
                code: Some(product.code),
                name: product.name,
                quantity: values.of("quantity").parse().unwrap_or(1),
                price: product.price?,
                picture: product.picture,
            };
            SentSpecial::Payment(Box::new(payment(item, values)))
        }
        TemplateKind::OrderDetails => {
            let item = OrderItem {
                code: None,
                name: values.owned("item"),
                quantity: 1,
                price: Money::read(values.of("amount"), found.sending.currency)?,
                picture: None,
            };
            SentSpecial::Payment(Box::new(payment(item, values)))
        }
        TemplateKind::OrderStatus => {
            let states = OrderState::ALL.into_iter();
            let mut named = states.filter(|state| state.name() == values.of("status"));
            SentSpecial::OrderStatus(OrderStatus {
                order: values.owned("order"),
                state: named.next()?,
                text: String::new(),
                footer: String::new(),
                reason: String::new(),
            })
        }
        TemplateKind::Default
        | TemplateKind::CopyCode
        | TemplateKind::OneTap(_)
        | TemplateKind::ZeroTap(_) => return None,
    })
}

fn cards(carousel: &Carousel) -> Vec<SentCard> {
    let cards = carousel.cards.iter();
    let cards = cards.map(|card| {
        let sides = carousel.buttons.iter().enumerate();
        let buttons = sides.filter_map(|(side, kind)| {
            Some(SentButton {
                kind: (*kind)?,
                text: card.labels[side].clone(),
                value: card.values[side].clone(),
            })
        });
        SentCard {
            file: card.file.clone(),
            text: if carousel.has_text {
                card.text.clone()
            } else {
                String::new()
            },
            buttons: buttons.collect(),
        }
    });
    cards.collect()
}

fn of_booking(booking: &Booking) -> SentBooking {
    SentBooking {
        join: booking.join.clone(),
        change: booking.change.clone(),
        notes: booking.notes.clone(),
        ..SentBooking::default()
    }
}

/// An order of one thing, with the other costs as the values have them.
fn payment(item: OrderItem, values: &Values) -> Payment {
    let currency = item.price.currency.clone();
    let (tax, delivery) = (
        values.amount("tax", &currency),
        values.amount("delivery", &currency),
    );
    let items = item.price.amount.saturating_mul(item.quantity.into());
    Payment {
        order: values.owned("order"),
        text: String::new(),
        footer: String::new(),
        items: vec![item],
        tax,
        delivery,
        discount: 0,
        total: Money {
            amount: items.saturating_add(tax).saturating_add(delivery),
            currency,
        },
        pay_before: None,
        through: values.owned("through"),
        button: PayButton::ReviewAndPay,
        deliver_to: None,
    }
}
