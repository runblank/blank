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

#[test]
fn accounts_are_read_as_meta_lists_them() {
    let code = |code: &str| json!({ "code": code, "description": "Something" });
    let list = json!({ "data": [{ "payment_configurations": [
        {
            "configuration_name": "Online orders", "provider_name": "RazorPay",
            "status": "Needs_Testing", "merchant_category_code": code("5712"),
            "purpose_code": code("00"),
        },
        { "configuration_name": "Shop UPI", "merchant_vpa": "ada@upi", "status": "Active" },
        { "configuration_name": "Something new", "status": "Asleep" },
    ] }] });
    let all = PaymentAccountAtMeta::all(&list).unwrap_or_default();
    let read: Vec<_> = all
        .iter()
        .map(|one| (one.name.as_str(), one.through.as_str(), one.stands))
        .collect();
    let online = ("Online orders", "razorpay", AccountStands::NeedsTesting);
    assert_eq!(read, [online, ("Shop UPI", BY_UPI, AccountStands::Active)]);
    assert!(PaymentAccountAtMeta::all(&json!({ "error": {} })).is_none());
}

#[test]
fn terms_are_only_accepted_at_meta() {
    let said = "Terms of Service acceptance pending. Use this link: https://fb.me/12345.";
    assert_eq!(
        payment_terms_at(said).as_deref(),
        Some("https://fb.me/12345")
    );
    assert!(payment_terms_at("Go to https://notfb.me/12345 now").is_none());
}
