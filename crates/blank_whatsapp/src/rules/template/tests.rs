//! One wrong case for each rule, and some that are fine.

use serde_json::{Value, json};

use super::*;

/// A template with nothing wrong, and what differs in it.
fn template(differs: Value) -> Template {
    let mut whole = json!({
        "name": "x",
        "language": "English",
        "category": "Marketing",
        "body": "Hi {{1}}, your order {{2}} is ready to collect.",
        "samples": { "1": "a", "2": "b" },
    });
    for (field, value) in differs.as_object().into_iter().flatten() {
        whole[field] = value.clone();
    }
    serde_json::from_value(whole).unwrap()
}

fn wrong(differs: Value) -> Vec<Refusal> {
    let flows = ["Visit".to_string()];
    let known = Known {
        flows: Some(&flows),
        country: "91",
        ..Known::default()
    };
    check(&template(differs), &known)
}

/// The template has this mistake, in this field.
#[track_caller]
fn has(differs: Value, at: &str, why: &str) {
    let wrong = wrong(differs);
    let found = wrong
        .iter()
        .any(|refusal| refusal.at.as_deref() == Some(at) && refusal.why.contains(why));
    assert!(found, "{at}: {why}, among {wrong:#?}");
}

/// Nothing stops the template.
#[track_caller]
fn fine(differs: Value) {
    let mut wrong = wrong(differs);
    wrong.retain(|refusal| !refusal.warns);
    assert_eq!(wrong, []);
}

fn body(text: &str) -> Value {
    json!({ "body": text })
}

#[test]
fn names() {
    fine(json!({}));
    has(json!({ "name": "" }), "name", "Enter a template name");
    has(json!({ "name": "New offer" }), "name", "Small letters");
    let taken = Known {
        name_taken: true,
        ..Known::default()
    };
    let deleted = Known {
        name_free_on: Some("January 20, 2027"),
        ..Known::default()
    };
    assert_eq!(
        check(&template(json!({})), &taken)[0].why,
        "x already exists in English."
    );
    assert_eq!(
        check(&template(json!({})), &deleted)[0].why,
        "You deleted x less than 30 days ago. You can use the name again on January 20, 2027."
    );
}

#[test]
fn messages() {
    let starts = "can't start with a variable";
    has(
        body("{{1}} is your order, ready to collect now."),
        "body",
        starts,
    );
    has(
        body("*{{1}}* is your order, ready to collect now."),
        "body",
        starts,
    );
    let ends = "can't end with a variable";
    has(body("Your order is ready to collect {{1}}"), "body", ends);
    has(body("Your order is ready to collect _{{1}}_"), "body", ends);
    has(
        body("Hi {{1}}{{2}}, your order is ready to collect."),
        "body",
        "one word between",
    );
    has(
        body("Hi {{1}} {{2}} {{3}} ok."),
        "body",
        "a lot of variables",
    );
    has(
        body("Hi {{1}}, this is ready.\n\n\nCome and see."),
        "body",
        "1 empty line",
    );
    has(body("Hi {{1}},      this is ready."), "body", "4 spaces");
    has(body(""), "body", "Enter the message");
    has(body(&"a".repeat(1025)), "body", "Up to 1,024 characters.");
    has(
        json!({ "samples": { "1": "a" } }),
        "samples.2",
        "Enter a sample",
    );
    has(
        body("Reply with your bank account number."),
        "body",
        ASKS_FOR_NUMBERS,
    );
    fine(body("Reply with your bank account number."));
    fine(body("नमस्ते {{1}}, बिल {{2}} तैयार है।"));
    fine(body(
        "Hi {{1}} {{2}}, your order is ready to collect in the shop.",
    ));
    fine(body("Hi {{1}},\n\nyour order is ready.\n\nCome by."));
    let known = Known {
        same_message: Some("order_ready"),
        ..Known::default()
    };
    assert_eq!(
        check(&template(json!({})), &known)[0].why,
        "order_ready already has this message and footer. Meta rejects duplicates."
    );
}
