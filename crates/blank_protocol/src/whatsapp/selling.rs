//! The catalog, payments, and what a business that sells online has to say about itself.

use blank_whatsapp::{FileRef, Money};
use serde::{Deserialize, Serialize};

/// One product of the catalog, as Meta has it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductLine {
    pub code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Money>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_stock: Option<i64>,
    pub state: ProductState,
    /// Why Meta rejected it, in Meta's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileRef>,
    pub description: String,
    pub changed_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductState {
    /// Meta approved it, and people see it.
    Shown,
    InReview,
    Rejected,
    /// It has no picture or no price, so Meta doesn't have it.
    NotSent,
}

/// How the catalog is set up.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSetup {
    /// The list its products come from.
    pub products: CatalogFrom,
    /// The id of the list orders are saved in. Missing when they only stay in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orders_go_to: Option<String>,
    /// What each number shows.
    pub numbers: Vec<CatalogNumber>,
    /// How many products Meta doesn't have, because something is missing in their rows.
    pub not_sent: u64,
}

/// Where the products come from.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum CatalogFrom {
    /// One of the owner's lists.
    List {
        /// The list's id and name.
        list: String,
        name: String,
        columns: ProductColumns,
    },
    /// A catalog the business already had at Meta.
    Meta { name: String },
}

/// Which column of the list holds what.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductColumns {
    pub name: Option<String>,
    pub price: Option<String>,
    pub picture: Option<String>,
    pub code: Option<String>,
    pub description: Option<String>,
    pub in_stock: Option<String>,
}

/// What people see of the catalog in a chat with one number.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogNumber {
    pub number: String,
    pub shows: bool,
    pub cart: bool,
    /// The address that opens the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// One payment that was asked for in a chat.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentLine {
    pub order: String,
    pub chat: String,
    pub person: String,
    pub amount: Money,
    /// The name of the account it goes to.
    pub through: String,
    pub state: PaymentState,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentState {
    Waiting,
    Paid,
    Failed,
    NotPaidInTime,
    /// The business canceled the order.
    Canceled,
    Refunded,
}

/// The ways the business takes payments.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentAccounts {
    /// Somebody accepted Meta's terms for payments.
    pub terms_accepted: bool,
    /// Where somebody accepts them, when Meta said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_at: Option<String>,
    pub accounts: Vec<PaymentAccount>,
}

/// One way to take payments.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentAccount {
    pub name: String,
    /// The payment service as Meta calls it, or `upi` for a UPI ID.
    pub service: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upi_id: Option<String>,
    /// It takes payments. Otherwise somebody has to sign in to the service first.
    pub active: bool,
    /// The service is signed in to and wants a test payment before the first real one.
    #[serde(default)]
    pub needs_testing: bool,
    /// Two codes that say what is sold and what the payments are for.
    pub merchant_code: String,
    pub purpose_code: String,
    /// How many orders wait to be paid through it.
    pub waiting: u64,
}

/// A way to take payments that is to be added.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPaymentAccount {
    pub name: String,
    /// The payment service as Meta calls it, or `upi` for a UPI ID.
    pub service: String,
    /// Empty for a payment service.
    #[serde(default)]
    pub upi_id: String,
    pub merchant_code: String,
    pub purpose_code: String,
}

/// Where the browser goes, so that somebody signs in to the payment service there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaymentSignIn {
    /// Missing for a UPI ID, which takes payments at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

/// What a business that sells online in India has to say about itself.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BusinessDetails {
    pub legal_name: String,
    /// The kind of business, such as Private company.
    pub kind: String,
    /// The business is registered.
    pub registered: bool,
    pub grievance_officer: Reachable,
    pub care: Reachable,
}

/// How somebody is reached.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reachable {
    pub name: String,
    pub email: String,
    pub landline: String,
    pub mobile: String,
}
