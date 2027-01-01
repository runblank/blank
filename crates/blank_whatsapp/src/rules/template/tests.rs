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

fn header(text: &str) -> Value {
    json!({ "header": { "kind": "text", "text": text } })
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

#[test]
fn variables_are_written_right() {
    has(
        body("Hi {{1}}, your order {{3}} is ready."),
        "body",
        "Number the variables in order: {{1}}, {{2}}.",
    );
    has(
        body("Hi {{2}}, your order {{1}} is ready."),
        "body",
        "in order",
    );
    has(
        body("Hi {{name}}, your order is ready."),
        "body",
        "is a name",
    );
    has(
        body("Hi {{a#}}, your order is ready."),
        "body",
        "isn't a variable",
    );
    has(
        body("Hi {{1}, your order is ready."),
        "body",
        "two brackets",
    );
    has(body("Hi {1}, your order is ready."), "body", "two brackets");
    let named = |text: &str| json!({ "variables": "name", "body": text });
    has(
        named("Hi {{First Name}}, your order is ready."),
        "body",
        "lowercase",
    );
    has(
        named("Hi {{1}}, your order is ready."),
        "body",
        "is a number",
    );
    has(
        named("Hi {{who}}, dear {{who}}, your order is ready."),
        "body",
        "{{who}} is used twice.",
    );
    fine(json!({
        "variables": "name",
        "header": { "kind": "text", "text": "Hi {{first_name}}, it is ready" },
        "header_samples": { "first_name": "A" },
        "body": "Hi {{first_name}}, your order is ready.",
        "samples": { "first_name": "A" },
    }));
}

#[test]
fn headers_and_footers() {
    has(header(""), "header.text", "Enter the header");
    has(
        header("Hello 🎉"),
        "header.text",
        "header can't have emojis",
    );
    has(header("A *big* sale"), "header.text", "formatting");
    has(
        header("{{1}} and {{2}} say hello"),
        "header.text",
        "1 variable",
    );
    has(
        header("Hello {{1}} there"),
        "header_samples.1",
        "Enter a sample",
    );
    let file = |kind: &str, name: &str, megabytes: u64| {
        let file = json!({ "name": name, "mime": "", "size": megabytes * 1024 * 1024 });
        json!({ "header": { "kind": kind, "file": file } })
    };
    has(
        json!({ "header": { "kind": "image", "file": null } }),
        "header.file",
        "Choose a JPG or PNG, up to 5 MB.",
    );
    has(
        file("video", "a.mov", 2),
        "header.file",
        "a.mov won't work here. Choose an MP4, up to 16 MB.",
    );
    has(
        file("document", "a.pdf", 120),
        "header.file",
        "up to 100 MB",
    );
    has(file("gif", "a.mp4", 4), "header.file", "up to 3.5 MB");
    fine(file("image", "a.JPG", 5));
    has(
        json!({ "footer": "For {{1}}" }),
        "footer",
        "footer can't have var",
    );
    has(
        json!({ "footer": "Bye 👋" }),
        "footer",
        "footer can't have emo",
    );
}
