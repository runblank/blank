use serde_json::{Value, json};

use super::*;

fn answer(payment: Value) -> Option<PaymentAtMeta> {
    PaymentAtMeta::read(&json!({ "payments": [payment] }), "1081")
}

#[test]
fn only_captured_is_paid() {
    let tried = |status: &str, at: i64| {
        json!({
            "id": "order_1", "pg_transaction_id": format!("pay_{at}"), "type": "razorpay",
            "status": status, "updated_timestamp": at, "method": { "type": "upi" },
            "error": { "code": "BAD_REQUEST_ERROR", "reason": "incorrect_pin" },
        })
    };
    let amount = json!({ "value": 1_646_200, "offset": 100 });
    let waits = json!({
        "reference_id": "1081", "status": "pending", "amount": amount, "currency": "INR",
    });
    let found = answer(waits.clone()).map(|found| (found.paid, found.tried.len()));
    assert_eq!(found, Some((false, 0)));

    let mut failed = waits.clone();
    failed["transactions"] = json!([tried("failed", 20)]);
    let found = answer(failed).unwrap_or_else(|| panic!("a payment that failed"));
    assert!(!found.paid && found.through().is_none());
    assert_eq!(found.tried[0].why.as_deref(), Some("incorrect_pin"));

    let mut paid = waits;
    paid["status"] = "captured".into();
    paid["transactions"] = json!([tried("success", 30), tried("failed", 20)]);
    paid["transactions"][0]["refunds"] = json!([{
        "id": "rfnd_1", "amount": { "value": "100", "offset": "100" },
        "speed_processed": "normal", "status": "pending", "created_timestamp": "40",
    }]);
    let found = answer(paid.clone()).unwrap_or_else(|| panic!("a payment that worked"));
    let through = found.through().map(|tried| (tried.at, tried.id.as_deref()));
    assert_eq!(through, Some((30, Some("pay_30"))));
    assert_eq!(found.amount.amount, 1_646_200);
    let refund = found.refunds.first();
    let refund = refund.map(|refund| (refund.went, refund.amount, refund.at));
    assert_eq!(refund, Some((Went::NotYet, Some(100), Some(40))));

    // What is said of another order is never taken for this one.
    assert!(PaymentAtMeta::read(&json!({ "payments": [paid] }), "1082").is_none());
}

#[test]
fn news_of_a_payment_is_no_news_of_a_message() {
    let told = json!({
        "id": "wamid.1", "type": "payment", "status": "captured", "timestamp": "1750000000",
        "payment": { "reference_id": "1081" },
    });
    let reference = PaymentTold::read(&told).map(|told| told.reference);
    assert_eq!(reference.as_deref(), Some("1081"));
    let message = json!({ "id": "wamid.1", "status": "delivered", "timestamp": "1750000000" });
    assert!(PaymentTold::read(&message).is_none());
}
