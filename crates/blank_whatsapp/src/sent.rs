//! A template as it was sent, with the values in it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ButtonKind, Category, FileRef, Header, OrderStatus, Payment, Product, ProductSection};

/// The finished parts of a template as they were sent to one person.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SentTemplate {
    pub name: String,
    pub language: String,
    pub category: Category,
    pub header: Header,
    pub body: String,
    pub footer: String,
    pub buttons: Vec<SentButton>,
    /// What only a special kind shows.
    pub special: Option<SentSpecial>,
    /// What was put in, under the names that `rules::values` has for it. Meta takes the values
    /// and not the finished text, so they are needed to send the message again.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentButton {
    pub kind: ButtonKind,
    pub text: String,
    /// The address, the phone number, the flow's name or the code.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
}

/// What a special kind of template shows beside its text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SentSpecial {
    Carousel {
        cards: Vec<SentCard>,
    },
    LimitedOffer {
        offer: String,
        code: String,
        /// In seconds since 1970 (UTC). Missing when it doesn't say when it ends.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ends: Option<i64>,
    },
    Booking(SentBooking),
    Catalog {
        product: Option<Product>,
    },
    Product {
        product: Product,
    },
    Products {
        sections: Vec<ProductSection>,
    },
    ProductCards {
        products: Vec<Product>,
        /// The words on every card's button. Missing when it opens the product in WhatsApp.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Payment(Box<Payment>),
    OrderStatus(OrderStatus),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SentCard {
    pub file: Option<FileRef>,
    pub text: String,
    pub buttons: Vec<SentButton>,
}

/// The details behind the button of a booking.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SentBooking {
    /// In seconds since 1970 (UTC).
    pub starts: i64,
    pub ends: Option<i64>,
    pub place: String,
    pub phone: String,
    pub email: String,
    pub join: String,
    pub change: String,
    pub notes: String,
}
