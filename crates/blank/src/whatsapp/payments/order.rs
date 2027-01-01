//! An order that was asked to be paid in a chat, as it stands now.

use blank_protocol::whatsapp::{PaymentNow, PaymentState};
use blank_whatsapp::{Content, OrderState, Payment, SentSpecial};

use crate::whatsapp::parts::{StateTone, When};

/// The order that a message asks to be paid, when it is such a message.
pub fn order_in(content: &Content) -> Option<&Payment> {
    match content {
        Content::Payment(payment) => Some(payment),
        Content::Template(sent) => match &sent.special {
            Some(SentSpecial::Payment(payment)) => Some(payment),
            _ => None,
        },
        _ => None,
    }
}

/// How an order stands.
#[derive(Clone, PartialEq, Eq)]
pub struct OrderNow {
    pub state: PaymentState,
    /// Since when, in seconds since 1970.
    pub at: i64,
    /// How it was paid, such as UPI.
    with: Option<String>,
    /// What the customer was told last about the order itself.
    pub step: Option<OrderState>,
}

impl From<PaymentNow> for OrderNow {
    fn from(now: PaymentNow) -> Self {
        Self {
            state: now.state,
            at: now.at,
            with: now.with,
            step: now.step,
        }
    }
}

impl OrderNow {
    /// An order that nobody has paid yet, asked for at this moment.
    pub fn waiting(at: i64) -> Self {
        Self {
            state: PaymentState::Waiting,
            at,
            with: None,
            step: None,
        }
    }

    /// The customer has paid, whatever became of the money since.
    pub fn was_paid(&self) -> bool {
        matches!(self.state, PaymentState::Paid | PaymentState::Refunded)
    }

    /// The colour and the word for the payment.
    pub fn mark(&self) -> (StateTone, &'static str) {
        match self.state {
            PaymentState::Waiting => (StateTone::Waits, "Waiting for payment"),
            PaymentState::Paid => (StateTone::Good, "Paid"),
            PaymentState::Failed => (StateTone::Bad, "Payment failed"),
            PaymentState::NotPaidInTime => (StateTone::Bad, "Not paid in time"),
            PaymentState::Canceled => (StateTone::Still, "Canceled"),
            PaymentState::Refunded => (StateTone::Still, "Refunded"),
        }
    }

    /// The quiet words behind it, for an order that can be paid until `until`.
    pub fn since(&self, until: Option<i64>) -> Option<String> {
        let on = |at: i64| When::at(at).full_date_and_time();
        Some(match self.state {
            PaymentState::Waiting => format!("until {}", on(until?)),
            PaymentState::Paid => match &self.with {
                Some(with) => format!("with {with}, {}", on(self.at)),
                None => on(self.at),
            },
            PaymentState::Failed => match until {
                Some(until) => format!("{}. They can try again until {}.", on(self.at), on(until)),
                None => on(self.at),
            },
            PaymentState::NotPaidInTime => {
                format!("It ended on {}.", on(until.unwrap_or(self.at)))
            }
            PaymentState::Canceled | PaymentState::Refunded => return None,
        })
    }
}
