//! Payments in chats and the orders they are for. The money goes from the customer straight to
//! the owner's account at a payment company. Blank asks for it, hears from Meta how it stands,
//! and never holds any.

mod refunds;

pub(super) use refunds::{RefundStands, Refunds};
