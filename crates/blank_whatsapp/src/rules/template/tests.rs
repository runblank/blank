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

fn buttons(buttons: Value) -> Value {
    json!({ "buttons": buttons })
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
    // Meta wrote it this way itself.
    let ready = json!({ "body": "Your order is ready to collect {{1}}", "ready": "order_1" });
    fine(ready);
    let form = json!({ "ready": "feedback_1_form", "buttons": [
        { "kind": "open flow", "text": "Give feedback" }] });
    fine(form.clone());
    let small = Known {
        no_forms: true,
        ..Known::default()
    };
    assert_eq!(
        check(&template(form), &small)[0].why,
        "You can use templates with a form once Meta lets you write to more than 250 people a day."
    );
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

#[test]
fn button_words() {
    let reply = |text: &str| json!({ "kind": "reply", "text": text });
    let one = |text: &str| buttons(json!([reply(text)]));
    has(one(""), "buttons.0.text", "Enter the button text");
    has(one("Hi {{1}}"), "buttons.0.text", "text can't have var");
    has(one("Yes 👍"), "buttons.0.text", "text can't have emo");
    has(one("*Yes*"), "buttons.0.text", "text can't have formatting");
    has(one(&"a".repeat(41)), "buttons.0.text", "Up to 40");
    has(
        buttons(json!([reply("Yes"), reply("yes ")])),
        "buttons.1.text",
        "same text",
    );
    let calls = json!([{ "kind": "call us on WhatsApp", "text": "a".repeat(21) }]);
    has(buttons(calls), "buttons.0.text", "Up to 20");
    let many: Vec<Value> = (0..11).map(|place| reply(&format!("b{place}"))).collect();
    has(buttons(json!(many)), "buttons", "10 buttons");
}

#[test]
fn which_buttons() {
    let site =
        |text: &str| json!({ "kind": "open website", "text": text, "value": "https://a.co" });
    has(
        buttons(json!([site("a"), site("b"), site("c")])),
        "buttons.2.kind",
        "Up to 2 of this button.",
    );
    has(
        buttons(json!([site("a"), { "kind": "reply", "text": "b" }])),
        "buttons",
        "WhatsApp on a computer",
    );
    let utility = |kind: &str| json!({ "category": "Utility", "buttons": [{ "kind": kind, "text": "Call us" }] });
    let only = "Only Marketing templates can have this button.";
    has(utility("stop promotions"), "buttons.0.kind", only);
    has(utility("call us on WhatsApp"), "buttons.0.kind", only);
    let ask = json!({ "kind": "may we call you" });
    fine(buttons(json!([ask])));
    has(
        buttons(json!([ask, { "kind": "reply", "text": "Yes" }])),
        "buttons.0.kind",
        "can't go next to",
    );
}

#[test]
fn what_stands_behind_a_button() {
    let site = |address: &str, dynamic: bool, sample: &str| {
        buttons(json!([{
            "kind": "open website", "text": "a",
            "value": address, "dynamic": dynamic, "sample": sample,
        }]))
    };
    let at = "buttons.0.value";
    has(site("", false, ""), at, "website address");
    has(site("a.co/x", false, ""), at, "must start with");
    has(site("https://a.co/{{1}}", false, ""), at, "Dynamic");
    has(
        site("https://a.co/{{1}}", true, ""),
        at,
        "Leave the variable out",
    );
    has(site("https://a.co/a b", false, ""), at, "can't have spaces");
    has(site("https://a", false, ""), at, "full web address");
    has(site("https://wa.me/919", false, ""), at, "WhatsApp links");
    let sample = "buttons.0.sample";
    has(site("https://a.co/", true, ""), sample, "sample address");
    has(
        site("https://a.co/", true, "https://b.co/1"),
        sample,
        "Start the sample",
    );
    fine(site("https://a.co/x?y=", true, "https://a.co/x?y=1"));

    let phone = |number: &str| {
        buttons(json!([{ "kind": "call phone number", "text": "a", "value": number }]))
    };
    has(phone("98765"), at, "An Indian number has 10 digits.");
    has(phone("+971 5"), at, "A UAE number has 8 or 9 digits.");
    has(phone(""), at, "Enter the phone number");
    fine(phone("+91 98765 43210"));
    fine(phone("1800 123 4567"));
    fine(phone("+49 30 1234567"));

    let code = |code: &str| buttons(json!([{ "kind": "copy code", "value": code }]));
    has(code(""), at, "sample code");
    fine(code("JAN12"));

    let flow = |name: &str, text: &str| {
        buttons(json!([{ "kind": "open flow", "text": text, "value": name }]))
    };
    fine(flow("Visit", "Book a visit"));
    has(flow("", "Book a visit"), at, "Choose a flow");
    has(flow("Old", "Book a visit"), at, "Old isn't published.");
    has(flow("Visit", &"x".repeat(26)), "buttons.0.text", "Up to 25");
}

#[test]
fn login_codes() {
    let code = |minutes: u32| {
        json!({
            "category": "Authentication", "body": "",
            "code": { "security": true, "expires_minutes": minutes, "button": "Copy code" },
        })
    };
    fine(code(5));
    has(code(95), "code.expires_minutes", "1 to 90");
    has(code(0), "code.expires_minutes", "1 to 90");
    let app = |kind: &str, package: &str, hash: &str| {
        json!({ "category": "Authentication", "kind": {
            "kind": kind, "label": "Autofill", "apps": [{ "package": package, "hash": hash }],
        } })
    };
    fine(app("one_tap", "com.example.shop", "K8a/AINcGX7"));
    has(
        app("one_tap", "shop", ""),
        "kind.apps.0.package",
        "looks like",
    );
    has(
        app("one_tap", "a.b", "abc"),
        "kind.apps.0.hash",
        "11 characters",
    );
    has(
        app("zero_tap", "a.b", "K8a/AINcGX7"),
        "kind.accepted",
        "accept this first",
    );
}

#[test]
fn special_kinds() {
    let kind = |kind: Value| json!({ "kind": kind });
    let card = |text: &str| {
        json!({
            "file": { "name": "a.jpg", "mime": "image/jpeg", "size": 10 },
            "text": text, "labels": ["See", "see"], "values": ["https://a.co", ""],
        })
    };
    let cards = kind(json!({
        "kind": "carousel", "has_text": true, "buttons": ["open website", "reply"],
        "cards": [card("One"), card("")],
    }));
    has(cards.clone(), "kind.cards.1.text", "every card, or to none");
    has(cards, "kind.cards.0.labels.1", "same text");
    let offer = json!({ "kind": "limited_offer", "label": "See", "address": "https://a.co" });
    has(kind(offer.clone()), "kind.offer", "up to 16 characters");
    let long = json!({ "kind": offer, "body": "a".repeat(601) });
    has(long, "body", "An offer can have 600 characters.");
    let links = "http://a.co ".repeat(4);
    has(
        kind(json!({ "kind": "booking", "join": "a", "notes": links })),
        "kind.notes",
        "up to 3 links",
    );
    has(
        kind(json!({ "kind": "checkout_button", "quick_replies": ["A", "a"] })),
        "kind.quick_replies",
        "same text",
    );
}

#[test]
fn small_mistakes_are_put_right() {
    let mut broken = template(json!({
        "body": "Hi {{2}},\n\n \n\nyour order {{4}} is ready to collect.",
        "samples": { "2": "Ella", "4": "1042" },
        "buttons": [{ "kind": "open website", "text": "See", "value": " a.co/x" }],
    }));
    let known = Known::default();
    let mut fixed = 0;
    while let Some(refusal) = check(&broken, &known)
        .iter()
        .find(|refusal| refusal.fix.is_some())
    {
        let (at, mistake) = (refusal.at.clone().unwrap(), refusal.fix.unwrap());
        fix(&mut broken, &at, mistake);
        fixed += 1;
    }
    assert_eq!(fixed, 3);
    assert_eq!(
        broken.body,
        "Hi {{1}},\n\nyour order {{2}} is ready to collect."
    );
    assert_eq!(broken.samples["1"], "Ella");
    assert_eq!(broken.samples["2"], "1042");
    assert_eq!(broken.buttons[0].value, "https://a.co/x");
}

#[test]
fn replies_stand_together() {
    let mut mixed = template(buttons(json!([
        { "kind": "reply", "text": "Yes" },
        { "kind": "copy code", "value": "JAN12" },
        { "kind": "stop promotions" },
    ])));
    settle(&mut mixed);
    let words: Vec<&str> = mixed
        .buttons
        .iter()
        .map(|button| button.text.as_str())
        .collect();
    assert_eq!(words, ["Yes", "Stop promotions", "Copy offer code"]);
    assert_eq!(mixed.footer, STOP_FOOTER);
}
