//! One case for each rule of what isn't a message or a template.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    Flow, Refusal, SaveAdGreeting, SaveLink, SaveSignupLink, SetCalls, SetNewChat, SetProfile,
};

use super::*;

fn read<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

/// The words of each refusal, with the field before them.
fn said(wrong: impl IntoIterator<Item = Refusal>) -> Vec<String> {
    let line = |no: Refusal| format!("{}: {}", no.at.unwrap_or_default(), no.why);
    wrong.into_iter().map(line).collect()
}

#[test]
fn flows() {
    let check = |parts: Value| {
        let screen = json!({"title": "Visit", "button": "Send", "parts": parts});
        let flow: Flow = read(json!({"name": "Visit", "screens": [screen]}));
        said(flow::check(&flow, false))
    };
    let part = |kind: &str, ask: &str| json!({"kind": kind, "ask": ask});
    let choice =
        |options: Value| json!([{"kind": "dropdown", "ask": "Which?", "options": options}]);
    assert!(check(json!([part("short answer", "Your name")])).is_empty());
    let at = "screens.0.parts";
    assert_eq!(
        check(json!([])),
        [format!("{at}: Add content to this screen.")]
    );
    assert_eq!(
        check(json!([part("short answer", "")])),
        [format!("{at}.0.ask: Enter a label.")]
    );
    assert_eq!(
        check(json!([part("short answer", "A question of 21 letters?")])),
        [format!("{at}.0.ask: Up to 20 characters.")]
    );
    assert_eq!(
        check(json!([
            part("photos", "Photos"),
            part("documents", "Papers")
        ])),
        [format!("{at}.1.kind: 1 on a screen")]
    );
    assert_eq!(
        check(choice(json!(["Tap", "tap"]))),
        [format!(
            "{at}.0.options: Two options can't have the same text."
        )]
    );
    assert_eq!(
        check(choice(json!(["Tap", ""]))),
        [format!("{at}.0.options: Fill in every option.")]
    );
    let flow = Flow::default();
    assert_eq!(
        said(flow::check(&flow, false))[0],
        "name: Enter a flow name."
    );
}

#[test]
fn links_and_greetings() {
    let link: SaveLink = read(json!({"name": "Van", "number": "Sales"}));
    assert!(links::check_link(&link, false).is_empty());
    assert_eq!(
        said(links::check_link(&link, true)),
        ["name: You already have a link with this name."]
    );
    let chat = |with: Value| said(links::check_new_chat(&read::<SetNewChat>(with)));
    assert_eq!(
        chat(json!({"number": "Sales", "questions": ["Open? 🙂"]})),
        ["questions: A question can't have emojis."]
    );
    let command = json!({"name": "price", "does": ""});
    assert_eq!(
        chat(json!({"number": "Sales", "commands": [command]})),
        ["commands: Give every command a name and a short description."]
    );
    let greeting: SaveAdGreeting = read(json!({"name": "Wardrobes", "text": ""}));
    assert_eq!(
        said(links::check_ad_greeting(&greeting, false)),
        ["text: Enter the greeting."]
    );
}

#[test]
fn signup_links() {
    let check = |message: &str, code: &str, policy: &str| {
        let link: SaveSignupLink = read(json!({
            "name": "Website", "number": "Sales", "sign_up_for": "Offers", "message": message,
            "code": code, "save_in": "People", "privacy_policy": policy,
        }));
        said(links::check_signup_link(&link))
    };
    let policy = "https://a.example/privacy";
    assert!(check("Use {{promo_code}}.", "NEW10", policy).is_empty());
    assert_eq!(
        check("Use {{promo_code}}.", "", policy),
        ["code: The message uses a code. Enter it here."]
    );
    assert_eq!(
        check("Hi {{1}}.", "", policy),
        ["message: {{1}} won't work here. Use {{promo_code}}."]
    );
    assert_eq!(
        check("Hi.", "NEW-10", policy),
        ["code: Letters and numbers only."]
    );
    assert_eq!(
        check("Hi.", "", "a.example"),
        ["privacy_policy: The address must start with http:// or https://."]
    );
}

#[test]
fn profiles_and_usernames() {
    let profile: SetProfile = read(json!({"name": "A shop", "email": "me@shop"}));
    assert_eq!(said(numbers::check_profile(&profile)).len(), 1);
    let profile: SetProfile = read(json!({"name": "A shop"}));
    assert_eq!(
        said(numbers::check_profile(&profile)),
        [
            "profile.email: Add an email address or a website. Meta wants at least one way to reach you."
        ]
    );
    for (name, why) in [
        ("a-shop", "Use only the letters a to z"),
        ("ab", "Use 3 to 35 characters."),
        ("123", "Use at least one letter."),
        ("a..shop", "It can't start or end with a period"),
        ("www.shop", "It can't start with www."),
        ("shop.com", "It can't end like a web address"),
    ] {
        let wrong = said(numbers::check_username(name));
        assert!(wrong.iter().any(|no| no.contains(why)), "{name}: {wrong:?}");
    }
    assert!(numbers::check_username("the.shop_1").is_empty());
    assert_eq!(
        numbers::wrong_pin("123456", "123457"),
        Some("The PINs don't match.")
    );
    assert_eq!(numbers::wrong_pin("123456", "1234"), None);
}

#[test]
fn hours_and_recordings() {
    let check = |with: Value| said(numbers::check_calls(&read::<SetCalls>(with)));
    let day = |times: Value| json!({"number": "Service", "hours": {"monday": times}});
    assert!(check(day(json!([["09:00", "13:00"], ["14:00", "24:00"]]))).is_empty());
    assert_eq!(
        check(day(json!([["17:00", "09:00"]]))),
        ["hours.monday: The opening time has to come before the closing time."]
    );
    assert_eq!(
        check(day(json!([["09:00", "13:00"], ["12:00", "18:00"]]))),
        ["hours.monday: The two times overlap."]
    );
    assert_eq!(
        check(json!({"number": "Service", "record": {"on": true}})),
        ["record.reason: Enter a reason. Meta won't record without one."]
    );
    let long = numbers::wrong_greeting(75).unwrap().why;
    assert!(long.starts_with("This recording is 1:15 long."));
}
