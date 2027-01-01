//! Payments and Meta: how the payment of an order stands there, and the accounts that the
//! money goes to.

mod accounts;
mod stands;
#[cfg(test)]
mod tests;

pub use accounts::{
    AccountStands, BY_UPI, PAYMENT_FIELD, PAYMENT_TERMS, PaymentAccountAtMeta, PaymentAccountNews,
    is_payment_company, payment_companies, payment_company, payment_terms_at,
};
pub use stands::{PaymentAtMeta, PaymentTold, RefundAtMeta, TriedToPay, Went};
