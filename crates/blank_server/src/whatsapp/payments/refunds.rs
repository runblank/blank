//! The refunds of one payment, as they are kept with it.

use blank_db::WhatsAppPayment;
use serde::Deserialize;

/// Money that goes back, or went back.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(in crate::whatsapp) struct Refunded {
    /// In the smallest unit of the payment's currency.
    pub(in crate::whatsapp) amount: i64,
    pub(in crate::whatsapp) state: RefundStands,
    /// When it last changed, in seconds since 1970 (UTC).
    pub(in crate::whatsapp) at: i64,
    #[serde(default)]
    pub(in crate::whatsapp) instant: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::whatsapp) enum RefundStands {
    #[serde(rename = "on its way")]
    OnItsWay,
    Refunded,
    Failed,
}

/// Reads the refunds of a payment.
pub(in crate::whatsapp) struct Refunds;

impl Refunds {
    /// All of them, the oldest first.
    pub(in crate::whatsapp) fn of(payment: &WhatsAppPayment) -> Vec<Refunded> {
        let all = payment.refunds.0.iter();
        all.filter_map(|refund| Refunded::deserialize(refund).ok())
            .collect()
    }
}
