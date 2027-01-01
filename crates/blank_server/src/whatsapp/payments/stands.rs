//! How a payment stands after Meta was asked about it, and when Meta is asked again. Meta's news
//! can get lost or come twice, so only what it answers changes anything here, and the same
//! answer a second time changes nothing.

use blank_db::WhatsAppPayment;
use blank_whatsapp::{PaymentAtMeta, Went};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// How long Blank asks about a payment without an end.
const ASKS_FOR: i64 = 90 * DAY;

/// What Meta said about an order when it was asked.
pub(super) enum Answer {
    Stands(PaymentAtMeta),
    /// Meta knows of no such order, so nobody can have paid it.
    Unknown,
    /// A no that says nothing about the order.
    None,
}

impl Answer {
    /// Writes into a payment what follows from this.
    pub(super) fn settle(&self, payment: &mut WhatsAppPayment, now: i64) {
        if let Answer::Stands(at_meta) = self {
            pay(payment, at_meta, now);
        }
        // It is only over when Meta surely knows of no payment.
        let over = payment.pay_until.filter(|until| *until <= now);
        if let (Some(until), true) = (over, is_open(payment) && !matches!(self, Answer::None)) {
            payment.state = "not paid in time".to_string();
            (payment.state_at, payment.why) = (until, None);
        }
        payment.ask_at = ask_at(payment, now);
    }
}

/// Whether the customer may still pay.
fn is_open(payment: &WhatsAppPayment) -> bool {
    matches!(payment.state.as_str(), "waiting" | "failed")
}

/// Money that came counts whatever was said before, also when the order had run out or was
/// canceled by then.
fn pay(payment: &mut WhatsAppPayment, at_meta: &PaymentAtMeta, now: i64) {
    let same =
        at_meta.amount.amount == payment.amount && at_meta.amount.currency == payment.currency;
    if matches!(payment.state.as_str(), "paid" | "refunded") {
        return;
    }
    if at_meta.paid && same {
        let through = at_meta.through();
        let at = through.map_or(now, |tried| tried.at);
        payment.state = "paid".to_string();
        (payment.state_at, payment.paid_at, payment.why) = (at, Some(at), None);
        payment.paid_with = through.and_then(|tried| Some(with(tried.with.as_ref()?)));
        payment.meta_id = through.and_then(|tried| tried.id.clone());
        return;
    }
    let Some(last) = at_meta.tried.last().filter(|_| is_open(payment)) else {
        return;
    };
    let state = match last.went {
        Went::Wrong => "failed",
        _ => "waiting",
    };
    if payment.state != state || last.went == Went::Wrong && payment.state_at != last.at {
        payment.state = state.to_string();
        payment.state_at = last.at;
        let why = last.why.as_ref().filter(|_| last.went == Went::Wrong);
        payment.why = why.map(|why| why.replace('_', " "));
    }
}

/// How it was paid, in a word that fits behind "with".
fn with(method: &str) -> String {
    match method {
        "upi" => "UPI".to_string(),
        "netbanking" => "net banking".to_string(),
        other => other.replace('_', " "),
    }
}

/// The same for a payment that Meta can't be asked about. When it goes to a UPI ID, only the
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

/// When Meta is asked again. Soon after something began, and less and less often after that.
fn ask_at(payment: &WhatsAppPayment, now: i64) -> Option<i64> {
    let after = |begun: i64, soon: i64, late: i64| now + (now - begun).clamp(soon, late);
    match payment.state.as_str() {
        "waiting" | "failed" => {
            let next = after(payment.at, 5 * MINUTE, 12 * HOUR);
            match payment.pay_until {
                Some(until) if until > now => Some(next.min(until + MINUTE)),
                _ => (now - payment.at < ASKS_FOR).then_some(next),
            }
        }
        // A payment that had begun can still come through.
        "not paid in time" | "canceled" => {
            let looks = [HOUR, DAY].into_iter();
            looks
                .map(|later| payment.state_at + later)
                .find(|at| *at > now)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ASKED: i64 = 1_800_000_000;

    /// An order of 168 rupees that can be paid for a day.
    fn order() -> WhatsAppPayment {
        WhatsAppPayment {
            order_number: "1090".to_string(),
            reference: "1090".to_string(),
            state: "waiting".to_string(),
            amount: 16_800,
            currency: "INR".to_string(),
            at: ASKED,
            state_at: ASKED,
            pay_until: Some(ASKED + DAY),
            ..WhatsAppPayment::default()
        }
    }

    fn says(status: &str, tried: Value) -> Answer {
        let all = json!({ "payments": [{
            "reference_id": "1090", "status": status, "currency": "INR",
            "amount": { "value": 16_800, "offset": 100 }, "transactions": tried,
        }] });
        Answer::Stands(PaymentAtMeta::read(&all, "1090").unwrap())
    }

    fn tried(status: &str, at: i64, refunds: Value) -> Value {
        json!([{
            "id": "T1", "pg_transaction_id": "P1", "status": status, "updated_timestamp": at,
            "method": { "type": "upi" }, "error": { "reason": "incorrect_pin" },
            "refunds": refunds,
        }])
    }

    #[test]
    fn a_payment_that_fails_then_runs_out_and_is_paid_all_the_same() {
        let mut order = order();
        let failed = says("pending", tried("failed", ASKED + 60, json!([])));
        failed.settle(&mut order, ASKED + 90);
        assert_eq!(
            (&*order.state, order.why.as_deref(), order.state_at),
            ("failed", Some("incorrect pin"), ASKED + 60)
        );

        // As long as Meta can't say it, it isn't over.
        let late = ASKED + DAY + 90;
        Answer::None.settle(&mut order, late);
        assert_eq!(order.state, "failed");
        Answer::Unknown.settle(&mut order, late);
        assert_eq!(
            (&*order.state, order.why.take()),
            ("not paid in time", None)
        );
        assert_eq!(order.ask_at, Some(ASKED + DAY + HOUR));

        let paid = says("captured", tried("success", late + 5, json!([])));
        paid.settle(&mut order, late + 9);
        assert_eq!((&*order.state, order.paid_at), ("paid", Some(late + 5)));
        assert_eq!(order.paid_with.as_deref(), Some("UPI"));
        assert_eq!(order.ask_at, None);
        // The same once more, and old news after it.
        let before = order.clone();
        paid.settle(&mut order, late + 500);
        failed.settle(&mut order, late + 600);
        Answer::Unknown.settle(&mut order, late + 700);
        assert!(order == before);
    }

    #[test]
    fn another_amount_is_not_this_order() {
        let mut order = WhatsAppPayment {
            amount: 16_900,
            ..order()
        };
        let paid = says("captured", tried("success", ASKED + 5, json!([])));
        paid.settle(&mut order, ASKED + 9);
        assert_eq!(order.state, "waiting");
    }
}
