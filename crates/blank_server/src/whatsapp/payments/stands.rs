//! How a payment stands, and when it is looked at again.

use blank_db::WhatsAppPayment;

/// Settles a payment that Meta can't be asked about. When it goes to a UPI ID, only the
/// owner's bank knows whether it came, so Blank says nothing of it. When its account is gone,
/// nobody can pay it any more.
pub(super) fn alone(payment: &mut WhatsAppPayment, by_upi: bool, now: i64) {
    payment.ask_at = None;
    if let Some(until) = payment.pay_until.filter(|_| !by_upi && is_open(payment)) {
        if until > now {
            payment.ask_at = Some(until);
        } else {
            payment.state = "not paid in time".to_string();
            (payment.state_at, payment.why) = (until, None);
        }
    }
}

/// Whether the customer may still pay.
fn is_open(payment: &WhatsAppPayment) -> bool {
    matches!(payment.state.as_str(), "waiting" | "failed")
}
