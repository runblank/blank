//! Payments and Meta: how the payment of an order stands there, and the accounts that the
//! money goes to.

mod stands;
#[cfg(test)]
mod tests;

pub use stands::{PaymentAtMeta, PaymentTold, RefundAtMeta, TriedToPay, Went};
