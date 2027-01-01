//! Payments in chats and the orders they are for. The money goes from the customer straight to
//! the owner's account at a payment company. Blank asks for it, hears from Meta how it stands,
//! and never holds any.

use std::sync::Arc;

use blank_protocol::whatsapp::Part;

use super::news;
use crate::shared::Shared;

pub(super) mod accounts;
mod goes_on;
pub(crate) mod look;
mod refund;
mod refunds;
mod remove;
pub(super) mod set_up;
mod stands;

pub(super) use goes_on::{order_in, steps_told};
pub(super) use refund::refund;
pub(super) use refunds::{RefundStands, Refunded, Refunds};
pub(super) use remove::remove_payment_account;

/// A payment or the step of an order is different now.
fn changed(shared: &Arc<Shared>, chat: &str) {
    news::changed(shared, &[Part::Payments, Part::Messages], Some(chat));
}
