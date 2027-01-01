//! The refunds of one payment, as they are kept with it.

use blank_db::{Stored, WhatsAppPayment};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Money that goes back, or went back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::whatsapp) struct Refunded {
    /// In the smallest unit of the payment's currency.
    pub(in crate::whatsapp) amount: i64,
    pub(in crate::whatsapp) state: RefundStands,
    /// When it last changed, in seconds since 1970 (UTC).
    pub(in crate::whatsapp) at: i64,
    /// The payment company's id of it. Missing as long as nobody knows whether Meta took it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::whatsapp) id: Option<String>,
    #[serde(default)]
    pub(in crate::whatsapp) instant: bool,
    /// When somebody asked for it.
    #[serde(default)]
    pub(in crate::whatsapp) asked_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::whatsapp) enum RefundStands {
    #[serde(rename = "on its way")]
    OnItsWay,
    Refunded,
    Failed,
}

/// Reads and writes the refunds of a payment.
pub(in crate::whatsapp) struct Refunds;

impl Refunds {
    /// All of them, the oldest first.
    pub(in crate::whatsapp) fn of(payment: &WhatsAppPayment) -> Vec<Refunded> {
        let all = payment.refunds.0.iter();
        all.filter_map(|refund| Refunded::deserialize(refund).ok())
            .collect()
    }

    /// How much of what was paid didn't go back, and isn't on its way either.
    pub(super) fn left(payment: &WhatsAppPayment) -> i64 {
        let all = Refunds::of(payment);
        let back = all.iter().filter(|refund| !refund.has_failed());
        let back: i64 = back.map(|refund| refund.amount).sum();
        match payment.state.as_str() {
            "refunded" => 0,
            _ => (payment.amount - back).max(0),
        }
    }

    /// Writes them, with how much went back in all.
    pub(super) fn keep(payment: &mut WhatsAppPayment, refunds: &[Refunded]) {
        let back = refunds.iter().filter(|refund| refund.is_refunded());
        let back: i64 = back.map(|refund| refund.amount).sum();
        payment.refunded = back.clamp(0, payment.amount);
        let refunds: Vec<Value> = refunds.iter().map(|refund| json!(refund)).collect();
        payment.refunds = Stored(refunds);
    }
}

impl Refunded {
    pub(in crate::whatsapp) fn has_failed(&self) -> bool {
        self.state == RefundStands::Failed
    }

    pub(super) fn is_refunded(&self) -> bool {
        self.state == RefundStands::Refunded
    }

    pub(super) fn is_on_its_way(&self) -> bool {
        self.state == RefundStands::OnItsWay
    }
}
