//! Products, orders and payments as they stand in a message.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{FileRef, Money};

/// A product as it was when the message was sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Product {
    pub code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Money>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileRef>,
}

/// Products under one title.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductSection {
    #[serde(default)]
    pub title: String,
    pub products: Vec<Product>,
}

/// One line of an order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderItem {
    /// Missing when it isn't in the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub name: String,
    pub quantity: u32,
    /// The price of one.
    pub price: Money,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileRef>,
}

/// What a customer ordered from the catalog, with what they wrote to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    #[serde(default)]
    pub text: String,
    pub items: Vec<OrderItem>,
    pub total: Money,
    /// The list of the owner's that it became a row of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_in: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<SavedRow>,
    /// The list that it should be a row of and that didn't take it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_in: Option<String>,
}

/// A row of one of the owner's lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRow {
    /// The id of the list, which stays when the list gets another name.
    pub list: String,
    /// What names the row in the list's table.
    pub key: Value,
}

/// An order with its sums, to be paid in the chat. How the payment stands is not in here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payment {
    /// The order number.
    pub order: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub footer: String,
    pub items: Vec<OrderItem>,
    /// In the smallest unit of the total's currency, as the other sums.
    #[serde(default)]
    pub tax: i64,
    #[serde(default)]
    pub delivery: i64,
    #[serde(default)]
    pub discount: i64,
    pub total: Money,
    /// In seconds since 1970 (UTC). Missing when there is no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pay_before: Option<i64>,
    /// The name of the payment account the money goes to.
    pub through: String,
    #[serde(default)]
    pub button: PayButton,
    /// Where goods are delivered to. Missing for a service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliver_to: Option<DeliverTo>,
}

/// WhatsApp's own words on the button of a payment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PayButton {
    #[default]
    #[serde(rename = "Review and Pay")]
    ReviewAndPay,
    #[serde(rename = "Pay Now")]
    PayNow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliverTo {
    pub name: String,
    pub address: String,
    pub city: String,
    pub state: String,
    pub pin: String,
}

/// How far an order is, as the customer is told. The last two are the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderState {
    Processing,
    #[serde(rename = "Partially shipped")]
    PartiallyShipped,
    Shipped,
    Completed,
    Canceled,
}

/// News about an order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderStatus {
    /// The order number.
    pub order: String,
    pub state: OrderState,
    pub text: String,
    #[serde(default)]
    pub footer: String,
    /// Why it was canceled, shown on the order's page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}
