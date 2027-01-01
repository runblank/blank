//! Why something can't be done with an order or a payment now.

use crate::{OrderState, Refusal};

/// The payment company hasn't been signed in to.
pub fn not_connected(account: &str, company: &str) -> Refusal {
    Refusal::at(
        "through",
        format!(
            "{account} isn't connected yet. Sign in to {company} in your browser and allow access."
        ),
    )
    .next("ask_person with connect payments")
}

/// The payment company wants to see one payment before the first real one. `through` is the
/// company, or the account.
pub fn test_payment_first(through: &str) -> Refusal {
    let why = format!("{through} wants a test payment first. Make one in Settings.");
    Refusal::at("through", why).next("ask_person with connect payments")
}

pub fn no_account() -> Refusal {
    Refusal::at(
        "through",
        "You haven't connected a way to take payments yet.",
    )
    .next("ask_person with connect payments")
}

/// Nobody has accepted Meta's terms for payments in chats.
pub fn accept_payment_terms() -> Refusal {
    Refusal::new("Accept the WhatsApp Payments terms at Meta first.")
}

pub fn only_indian_numbers() -> Refusal {
    Refusal::new("Meta takes payments in chats only from Indian numbers.")
        .next("send_message with a payment link of their own")
}

pub fn paid(order: &str) -> Refusal {
    Refusal::new(format!("Order {order} is paid.")).next("nothing")
}

/// It is paid, so the order can't be canceled any more.
pub fn already_paid() -> Refusal {
    Refusal::at("state", "Already paid").next("refund")
}

/// The same while somebody writes the message about it.
pub fn no_cancel_when_paid() -> Refusal {
    Refusal::at(
        "state",
        "Meta can't cancel a paid order. Refund it instead.",
    )
    .next("refund")
}

/// Nothing comes after the state the order has.
pub fn order_is_over(state: OrderState) -> Refusal {
    let state = state.name().to_lowercase();
    Refusal::new(format!(
        "This order is {state}. Its state can't change any more."
    ))
    .next("nothing")
}

pub fn not_paid(order: &str) -> Refusal {
    Refusal::new(format!(
        "Order {order} isn't paid, so there's nothing to refund."
    ))
    .next("change_order with Canceled")
}

/// The money went straight to a UPI ID.
pub fn refund_by_hand() -> Refusal {
    Refusal::new("Refund from your UPI app")
        .next("tell the person: this money never went through a payment company")
}

/// What stands at a refund that the payment company didn't do.
pub const REFUND_FAILED: &str = "The refund didn't go through. Try again.";

/// The account it was paid to was removed. `through` is the payment company, or the account.
pub fn refund_there(through: &str) -> Refusal {
    Refusal::new(format!(
        "This was paid through {through}, which isn't connected anymore. Refund it there."
    ))
    .next("tell the person")
}

pub fn refunded() -> Refusal {
    Refusal::new("Done").next("nothing")
}

/// A catalog on an Indian number needs the details of the business first.
pub fn details_first() -> Refusal {
    Refusal::at(
        "business_details",
        "Fill these in first. Indian law requires them if you sell online.",
    )
    .next("set_business_details")
}

pub fn product_not_rejected() -> Refusal {
    Refusal::new("Meta hasn't rejected this product.").next("nothing")
}

/// Stands with a message that went out without a product.
pub fn product_left_out(product: &str) -> String {
    format!("{product} was left out because it's no longer in the catalog.")
}

pub fn product_is_gone(product: &str) -> Refusal {
    Refusal::new(format!("{product} is sold out or not in the catalog.")).next("another product")
}
