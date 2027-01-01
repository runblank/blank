//! How a payment stands after Meta was asked about it, and when Meta is asked again. Meta's news
//! can get lost or come twice, so only what it answers changes anything here, and the same
//! answer a second time changes nothing.

use blank_db::WhatsAppPayment;
use blank_whatsapp::{PaymentAtMeta, RefundAtMeta, Went};

use super::refunds::{RefundStands, Refunded, Refunds};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// How long Blank asks about a payment without an end, and about a refund.
const ASKS_FOR: i64 = 90 * DAY;

/// How long a refund may be missing at Meta until it is sure that Meta never took it.
const REFUND_SHOWS: i64 = 5 * MINUTE;

/// What Meta said about an order when it was asked.
pub(super) enum Answer {
    Stands(PaymentAtMeta),
    /// Meta knows of no such order, so nobody can have paid it.
    Unknown,
    /// A no that says nothing about the order.
    None,
}

/// Writes into a payment what follows from what Meta said by each reference of its order, as the
/// customer can pay by every one of them. The one that was paid first is the order's own from
/// then on. Gives what was paid besides, each as a payment of its own.
pub(super) fn settle(
    answers: &[(String, Answer)],
    payment: &mut WhatsAppPayment,
    now: i64,
) -> Vec<WhatsAppPayment> {
    let paid_at = |answer: &Answer| match answer {
        Answer::Stands(at_meta) if is_paid(payment, at_meta) => {
            Some(at_meta.through().map_or(now, |tried| tried.at))
        }
        _ => None,
    };
    let paid: Vec<_> = answers
        .iter()
        .filter_map(|one| Some((paid_at(&one.1)?, one)))
        .collect();
    let tried_at = |answer: &Answer| match answer {
        Answer::Stands(at_meta) => Some(at_meta.tried.last()?.at),
        _ => None,
    };
    let own = || {
        let mut all = answers.iter();
        all.find(|(reference, _)| *reference == payment.reference)
    };
    let first = paid.iter().min_by_key(|(at, _)| *at).map(|(_, one)| *one);
    let counts = match payment.state.as_str() {
        "paid" | "refunded" => own(),
        _ => first
            // It isn't sure then that nobody paid it.
            .or_else(|| (answers.iter()).find(|(_, answer)| matches!(answer, Answer::None)))
            .or_else(|| {
                let tried = answers
                    .iter()
                    .filter(|(_, answer)| tried_at(answer).is_some());
                tried.max_by_key(|(_, answer)| tried_at(answer))
            })
            .or_else(own),
    };
    if let Some((reference, answer)) = counts {
        if first.is_some() {
            payment.reference.clone_from(reference);
        }
        answer.settle(payment, now);
    }
    if answers.len() > 1 && payment.ask_at.is_none() {
        payment.ask_at = may_be_paid_until(payment, now);
    }
    let besides = paid.iter().filter(|(_, one)| one.0 != payment.reference);
    let besides = besides.map(|(_, (reference, answer))| {
        let mut besides = WhatsAppPayment {
            reference: reference.clone(),
            state: "waiting".to_string(),
            message: None,
            list: None,
            row: None,
            ..payment.clone()
        };
        Refunds::keep(&mut besides, &[]);
        answer.settle(&mut besides, now);
        besides
    });
    besides.collect()
}

impl Answer {
    /// Writes into a payment what follows from this.
    fn settle(&self, payment: &mut WhatsAppPayment, now: i64) {
        if let Answer::Stands(at_meta) = self {
            pay(payment, at_meta, now);
            give_back(payment, &at_meta.refunds, now);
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

/// Whether the money of this order is there. Another amount is another order.
fn is_paid(payment: &WhatsAppPayment, at_meta: &PaymentAtMeta) -> bool {
    let (of, costs) = (&at_meta.amount, payment.amount);
    at_meta.paid && of.amount == costs && of.currency == payment.currency
}

/// Money that came counts whatever was said before, also when the order had run out or was
/// canceled by then.
fn pay(payment: &mut WhatsAppPayment, at_meta: &PaymentAtMeta, now: i64) {
    if matches!(payment.state.as_str(), "paid" | "refunded") {
        return;
    }
    if is_paid(payment, at_meta) {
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

/// Takes in how the refunds stand.
fn give_back(payment: &mut WhatsAppPayment, at_meta: &[RefundAtMeta], now: i64) {
    let mut kept = Refunds::of(payment);
    for refund in at_meta {
        let known = kept
            .iter()
            .position(|kept| kept.id.as_ref() == Some(&refund.id));
        // One whose answer got lost has no id yet.
        let lost = || {
            let mut kept = kept.iter();
            kept.rposition(|kept| kept.id.is_none() && Some(kept.amount) == refund.amount)
        };
        match known.or_else(lost) {
            Some(place) => told(&mut kept[place], refund, now),
            // Somebody did it at the payment company.
            None => {
                let Some(amount) = refund.amount else {
                    continue;
                };
                let at = refund.at.unwrap_or(now);
                let mut new = Refunded {
                    amount,
                    state: RefundStands::OnItsWay,
                    at,
                    id: None,
                    instant: refund.instant,
                    asked_at: at,
                };
                told(&mut new, refund, now);
                kept.push(new);
            }
        }
    }
    for refund in &mut kept {
        let never_came = refund.id.is_none() && now - refund.asked_at >= REFUND_SHOWS;
        if refund.is_on_its_way() && never_came {
            (refund.state, refund.at) = (RefundStands::Failed, now);
        }
    }
    Refunds::keep(payment, &kept);
    if payment.state == "paid" && payment.refunded >= payment.amount {
        payment.state = "refunded".to_string();
        let last = kept.iter().map(|refund| refund.at).max();
        payment.state_at = last.unwrap_or(now);
    }
}

/// Takes in what Meta said about one refund.
pub(super) fn told(kept: &mut Refunded, refund: &RefundAtMeta, now: i64) {
    let state = match refund.went {
        Went::Through => RefundStands::Refunded,
        Went::NotYet => RefundStands::OnItsWay,
        Went::Wrong => RefundStands::Failed,
    };
    if kept.state != state || kept.id.is_none() {
        (kept.state, kept.at) = (state, refund.at.unwrap_or(now));
    }
    kept.id = Some(refund.id.clone());
    kept.instant = refund.instant;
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

/// How long it is until Meta is asked again about what began then. Soon at first, and less and
/// less often after that.
fn after(now: i64, begun: i64, soon: i64, late: i64) -> i64 {
    now + (now - begun).clamp(soon, late)
}

/// When Meta is asked again as long as the customer may pay.
fn while_open(payment: &WhatsAppPayment, now: i64) -> Option<i64> {
    let next = after(now, payment.at, 5 * MINUTE, 12 * HOUR);
    match payment.pay_until {
        Some(until) if until > now => Some(next.min(until + MINUTE)),
        _ => (now - payment.at < ASKS_FOR).then_some(next),
    }
}

/// The same for what is over, as a payment that had begun can still come through.
fn once_over(over: i64, now: i64) -> Option<i64> {
    let looks = [HOUR, DAY].into_iter();
    looks.map(|later| over + later).find(|at| *at > now)
}

/// When Meta is asked again about an order that is paid, and that another card asks for too.
fn may_be_paid_until(payment: &WhatsAppPayment, now: i64) -> Option<i64> {
    match payment.pay_until {
        Some(until) if until <= now => once_over(until, now),
        _ => while_open(payment, now),
    }
}

/// When Meta is asked again.
fn ask_at(payment: &WhatsAppPayment, now: i64) -> Option<i64> {
    let refunds = Refunds::of(payment);
    let refund = refunds.iter().find(|refund| refund.is_on_its_way());
    if let Some(refund) = refund {
        let asks = now - refund.asked_at < ASKS_FOR;
        return asks.then(|| after(now, refund.asked_at, MINUTE, 6 * HOUR));
    }
    match payment.state.as_str() {
        "waiting" | "failed" => while_open(payment, now),
        "not paid in time" | "canceled" => once_over(payment.state_at, now),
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

    fn says(status: &str, tried: Value, reference: &str) -> Answer {
        let all = json!({ "payments": [{
            "reference_id": reference, "status": status, "currency": "INR",
            "amount": { "value": 16_800, "offset": 100 }, "transactions": tried,
        }] });
        Answer::Stands(PaymentAtMeta::read(&all, reference).unwrap())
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
        let failed = says("pending", tried("failed", ASKED + 60, json!([])), "1090");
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

        let paid = says("captured", tried("success", late + 5, json!([])), "1090");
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
    fn whichever_card_is_paid_the_order_is_paid_and_a_second_one_is_kept() {
        let mut order = WhatsAppPayment {
            reference: "1090-2".to_string(),
            ..order()
        };
        let by = |first: Answer, second: Answer| {
            [("1090".to_string(), first), ("1090-2".to_string(), second)]
        };
        let paid =
            |id: &str, at: i64| says("captured", tried("success", ASKED + at, json!([])), id);
        let waits = || says("pending", json!([]), "1090-2");

        let first = by(paid("1090", 50), waits());
        assert!(settle(&first, &mut order, ASKED + 60).is_empty());
        assert_eq!((&*order.state, &*order.reference), ("paid", "1090"));
        // The other card can still be paid.
        assert_eq!(order.ask_at, Some(ASKED + 60 + 5 * MINUTE));

        let both = by(paid("1090", 50), paid("1090-2", 70));
        let besides = settle(&both, &mut order, ASKED + 80);
        assert_eq!(
            (&*order.reference, order.paid_at),
            ("1090", Some(ASKED + 50))
        );
        let [besides] = besides.as_slice() else {
            panic!("the second payment is missing");
        };
        assert_eq!((&*besides.state, &*besides.reference), ("paid", "1090-2"));
        assert_eq!(besides.paid_at, Some(ASKED + 70));

        // It is over once nobody can pay any card.
        assert_eq!(settle(&both, &mut order, ASKED + 3 * DAY).len(), 1);
        assert_eq!(order.ask_at, None);
    }

    #[test]
    fn another_amount_is_not_this_order() {
        let mut order = WhatsAppPayment {
            amount: 16_900,
            ..order()
        };
        let paid = says("captured", tried("success", ASKED + 5, json!([])), "1090");
        paid.settle(&mut order, ASKED + 9);
        assert_eq!(order.state, "waiting");
    }

    #[test]
    fn refunds_come_back_once() {
        let mut order = order();
        says("captured", tried("success", ASKED + 5, json!([])), "1090")
            .settle(&mut order, ASKED + 9);
        // Blank asked for one, and the answer got lost.
        let asked = Refunded {
            amount: 6_800,
            state: RefundStands::OnItsWay,
            at: ASKED + 100,
            id: None,
            instant: false,
            asked_at: ASKED + 100,
        };
        Refunds::keep(&mut order, &[asked]);
        let refund = |id: &str, value: i64, status: &str| {
            json!({
                "id": id, "status": status, "updated_timestamp": ASKED + 130,
                "amount": { "value": value, "offset": 100 }, "speed_processed": "normal",
            })
        };
        let one = json!([refund("R1", 6_800, "pending")]);
        says("captured", tried("success", ASKED + 5, one), "1090").settle(&mut order, ASKED + 200);
        assert_eq!(Refunds::of(&order).len(), 1);
        assert_eq!(Refunds::of(&order)[0].id.as_deref(), Some("R1"));
        assert!(order.ask_at.is_some() && order.refunded == 0);

        let both = [
            refund("R1", 6_800, "completed"),
            refund("R2", 10_000, "completed"),
        ];
        let whole = says("captured", tried("success", ASKED + 5, json!(both)), "1090");
        whole.settle(&mut order, ASKED + 300);
        assert_eq!((&*order.state, order.refunded), ("refunded", 16_800));
        let before = order.clone();
        whole.settle(&mut order, ASKED + 900);
        assert!(order == before && order.ask_at.is_none());
    }

    #[test]
    fn a_refund_that_meta_never_took_failed() {
        let mut order = order();
        let paid = says("captured", tried("success", ASKED + 5, json!([])), "1090");
        paid.settle(&mut order, ASKED + 9);
        let asked = Refunded {
            amount: 16_800,
            state: RefundStands::OnItsWay,
            at: ASKED + 100,
            id: None,
            instant: false,
            asked_at: ASKED + 100,
        };
        Refunds::keep(&mut order, &[asked]);
        paid.settle(&mut order, ASKED + 160);
        assert!(Refunds::of(&order)[0].is_on_its_way());
        paid.settle(&mut order, ASKED + 100 + REFUND_SHOWS);
        assert_eq!(Refunds::of(&order)[0].state, RefundStands::Failed);
        assert_eq!((&*order.state, order.refunded), ("paid", 0));
    }
}
