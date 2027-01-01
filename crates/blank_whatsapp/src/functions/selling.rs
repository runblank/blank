//! What can be done with the catalog, orders and payments.

use serde::{Deserialize, Serialize};

use crate::{DeliverTo, OrderState, PayButton};

use super::{Sent, Stands, library};

/// Says which list holds the products and what each of its columns is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetCatalog {
    pub list: String,
    pub columns: CatalogColumns,
    /// The list orders are saved in. Missing when they only stay in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orders_go_to: Option<String>,
    /// The numbers whose customers see the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_on: Option<Vec<String>>,
    /// From a form: the numbers whose customers can fill a cart. Missing: all that show it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cart_on: Option<Vec<String>>,
}

/// Which column holds what. Empty while nobody has chosen one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CatalogColumns {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub price: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture: String,
    /// Missing: Blank takes the row's own key.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stock: String,
}

/// How many products go to Meta, and which can't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogStands {
    pub going: u64,
    /// The code or name of a product, and what it lacks.
    pub not_going: Vec<(String, String)>,
}

library!(SetCatalog, "set_catalog", Inside, Change "products", CatalogStands);

/// Sends an order that can be paid in the chat.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskForPayment {
    pub to: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The order number.
    pub order: String,
    pub items: Vec<AskedItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra: Option<Extra>,
    /// Like `1 day` or `3 hours`, or `no limit`. Missing: one day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pay_within: Option<String>,
    /// The name of a payment account. Missing when there is only one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<String>,
    /// Where goods are delivered to. Missing for a service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliver_to: Option<Delivery>,
    /// From a form: what stands under the message, and the words on the button.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub footer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<PayButton>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskedItem {
    pub name: String,
    pub quantity: f64,
    /// The price of one, in the whole unit of the currency, such as rupees.
    pub price: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// What comes on top, and what is taken off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Extra {
    pub tax: f64,
    pub delivery: f64,
    pub discount: f64,
}

/// An address in one line, or in the parts a form has.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Delivery {
    Line(String),
    Parts(DeliverTo),
}

library!(AskForPayment, "ask_for_payment", Person, Add "payments", Sent);

/// Tells the customer how far their order is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeOrder {
    pub order: String,
    pub state: OrderState,
    /// Missing: Blank's own sentence for the state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// From a form: why it was canceled, and what stands under the message.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub footer: String,
}

library!(ChangeOrder, "change_order", Person, Change "payments", Sent);

/// Gives money back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refund {
    pub order: String,
    /// In the whole unit of the currency. Missing: everything that is left of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<RefundSpeed>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RefundSpeed {
    #[default]
    Normal,
    Instant,
}

library!(Refund, "refund", Money, Change "payments", Stands);

/// Asks Meta to look again at a product it rejected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskProductReview {
    /// The product's code.
    pub product: String,
}

library!(AskProductReview, "ask_product_review", Inside, Change "products", Stands);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemovePaymentAccount {
    pub account: String,
}

/// How many orders were still waiting to be paid there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedAccount {
    pub waiting: u64,
}

library!(RemovePaymentAccount, "remove_payment_account", Final, Delete "payment_accounts", RemovedAccount);

/// What a business that sells online in India has to say about itself.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetBusinessDetails {
    pub legal_name: String,
    /// Like Private company.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// From a form: whether the business is registered, where its kind doesn't say so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered: Option<bool>,
    pub grievance_officer: ReachedAt,
    pub care: ReachedAt,
}

/// How somebody is reached.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReachedAt {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub email: String,
    /// The mobile number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub phone: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub landline: String,
}

/// What is still missing, as the fields that are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StillMissing {
    pub missing: Vec<String>,
}

library!(SetBusinessDetails, "set_business_details", Inside, Change "accounts", StillMissing);
