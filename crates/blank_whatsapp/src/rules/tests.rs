//! One case for each rule of what isn't a message or a template.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    Booking, Clock, Flow, Header, LimitedOffer, Money, Refusal, SaveAdGreeting, SaveCampaign,
    SaveLink, SaveSignupLink, SetCalls, SetNewChat, SetOffers, SetProfile, Template, TemplateKind,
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
    assert!(links::can_sign_up_with("+919000000001"));
    assert!(links::can_sign_up_with("+12015550100"));
    assert!(!links::can_sign_up_with("+447700900000"));
    assert!(!links::can_sign_up_with("+35312345678"));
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

#[test]
fn campaigns_and_prices() {
    let campaign = |meta: Value| -> SaveCampaign {
        read(json!({
            "name": "New year", "template": "offer", "from": "Sales",
            "audience": {"list": "Customers"}, "values": {}, "meta_chooses": meta,
        }))
    };
    let known = campaigns::Known {
        people: 28,
        now: 1_000,
        ..campaigns::Known::default()
    };
    let everyone = campaign(Value::Null);
    assert!(campaigns::check(&everyone, &known).is_empty());
    let late = campaigns::Known {
        starts: Some(900),
        ..known.clone()
    };
    assert_eq!(
        said(campaigns::check(&everyone, &late)),
        ["at: Choose a time in the future."]
    );
    let meta = campaign(json!({
        "looks_for": "most link taps", "budget": 0, "budget_is": "in total",
    }));
    assert_eq!(
        said(campaigns::check(&meta, &known)),
        [
            "meta_chooses.budget: Enter an amount, like 1,500.",
            "meta_chooses.looks_for: This template has no link to tap.",
            "audience: Meta needs at least 100 people, and this audience has 28.",
        ]
    );
    let prices = |with: Value| said(offers::check_prices(&read::<SetOffers>(with), "INR"));
    assert!(prices(json!({"highest_price": 0.75, "other_countries": {"Brazil": 7.5}})).is_empty());
    assert_eq!(
        prices(json!({"highest_price": 0.75, "other_countries": {"Brazil": 8}})),
        ["other_countries.Brazil: Meta allows up to 10 times your price, ₹7.50."]
    );
}

#[test]
fn values_of_a_template() {
    let clock = Clock::of(Some("Asia/Kolkata"));
    let sending = values::Sending {
        at: clock.read("2027-01-05 10:00").unwrap(),
        clock: &clock,
        currency: "INR",
    };
    let check = |template: &Template, values: Value| {
        let values: BTreeMap<String, String> = read(values);
        said(values::check(template, &values, &sending))
    };
    let mut template = Template {
        body: "Hi {{1}}, please pay {{2}}.".to_string(),
        ready_types: BTreeMap::from([("2".to_string(), "AMOUNT".to_string())]),
        ..Template::default()
    };
    assert!(check(&template, json!({"1": "Alex", "2": "₹18,400"})).is_empty());
    assert_eq!(
        check(&template, json!({"1": "Alex\nReed", "2": "a lot"})),
        [
            "values.1: This can't have line breaks, tabs or more than 4 spaces in a row.",
            "values.2: This has to be an amount, like ₹18,400.",
        ]
    );
    template.body = "See you soon.".to_string();
    template.header = Header::Location { place: None };
    let place = json!({"header.place": "the yard", "header.name": "Our workshop"});
    assert_eq!(
        check(&template, place),
        [
            "values.header.place: Paste a link from Google Maps, or a latitude and longitude \
             like 12.9716, 77.5946.",
            "values.header.address: This can't be empty.",
        ]
    );
    template.header = Header::None;
    template.kind = TemplateKind::Booking(Booking::default());
    assert_eq!(
        check(
            &template,
            json!({"starts": "2027-01-04 10:00", "email": "me"})
        ),
        [
            "values.starts: This date will have passed when the message goes out.",
            "values.email: This isn't an email address.",
            "values.place: Enter a place or a phone number. Meta needs at least one.",
        ]
    );
    let ends =
        json!({"starts": "2027-01-08 10:00", "ends": "2027-01-08 09:00", "place": "Hill Road"});
    assert_eq!(
        check(&template, ends),
        ["values.ends: This has to be after the start."]
    );
    let campaign = |template: &Template, values: Value| {
        said(values::check_campaign(template, &read(values), &sending))
    };
    let booking = json!({"starts": {"column": "visit"}, "place": {"column": "address"}});
    assert!(campaign(&template, booking).is_empty());
    template.kind = TemplateKind::LimitedOffer(LimitedOffer {
        shows_end: true,
        ..LimitedOffer::default()
    });
    assert_eq!(
        campaign(
            &template,
            json!({"ends": {"text": "2027-01-05 09:00"}, "code": {"text": "DOORS15"}})
        ),
        ["values.ends: The offer ends before the message goes out."]
    );
    assert_eq!(
        campaign(&template, json!({"code": {"column": "code"}})),
        ["values.ends: Choose a date."]
    );
    template.kind = TemplateKind::OrderDetails;
    let order = |order: Value| {
        let mut wrong = campaign(&template, json!({"order": order}));
        wrong.retain(|no| no.starts_with("values.order"));
        wrong
    };
    assert_eq!(
        order(json!({"text": "1081"})),
        ["values.order: Every customer needs their own order number. Choose a column."]
    );
    assert!(order(json!({"column": "number"})).is_empty());
    template.kind = TemplateKind::SeveralProducts;
    let values = read(json!({"products": "Shelves:A1,A2;Pots:B7"}));
    let codes = values::codes(&template, &values);
    assert_eq!(codes.len(), 3);
    assert_eq!(codes[2], ("products".to_string(), "B7".to_string()));
}

#[test]
fn what_a_ready_template_takes() {
    for (kind, fine, wrong) in [
        ("AMOUNT", "18,400 INR", "18 400"),
        ("DATE", "January 5, 2027", "soon"),
        ("PHONE NUMBER", "+91 90000 00001", "call me"),
        ("EMAIL", "me@shop.example", "me@shop"),
        ("NUMBER", "1042", "10 42"),
    ] {
        assert_eq!(values::wrong_ready(kind, fine), None, "{fine}");
        assert!(values::wrong_ready(kind, wrong).is_some(), "{wrong}");
    }
    assert_eq!(values::wrong_ready("TEXT", "anything"), None);
}

#[test]
fn payments() {
    let asked = |with: Value| {
        let mut asked = json!({
            "to": "Dana", "text": "You can pay here.", "order": "1081",
            "items": [{"name": "Shelf", "quantity": 2, "price": 100}],
        });
        for (field, value) in with.as_object().unwrap() {
            asked[field] = value.clone();
        }
        read::<crate::AskForPayment>(asked)
    };
    let check = |with: Value| said(selling::check_payment(&asked(with), "INR"));
    assert!(check(json!({})).is_empty());
    let sums = asked(json!({"extra": {"tax": 18, "discount": 50}})).sums("INR");
    assert_eq!(sums.unwrap().total, 16_800);
    // Three times 33.33 and one paisa more is exactly a hundred.
    let thirds = json!({
        "items": [{"name": "Shelf", "quantity": 3, "price": 33.33}], "extra": {"tax": 0.01},
    });
    assert_eq!(asked(thirds).sums("INR").unwrap().total, 10_000);
    let huge = json!({"items": [{"name": "Shelf", "quantity": 9_999_999, "price": 9e12}]});
    assert!(asked(huge).sums("INR").is_none());
    assert!(check(json!({"order": "INV/26-27/001"})).is_empty());
    assert_eq!(
        check(json!({"items": [{"name": "Shelf", "quantity": 1.5, "price": 100}]})),
        ["items.0: The quantity has to be a whole number, 1 or more."]
    );
    assert_eq!(
        check(json!({"extra": {"discount": 200}})),
        ["extra.discount: The discount has to be less than the price of the products."]
    );
    assert_eq!(selling::pay_within("3 hours"), Ok(Some(10_800)));
    assert_eq!(selling::pay_within("no limit"), Ok(None));
    assert!(selling::pay_within("2 minutes").is_err());
    let paid = Money::of(13_450.0, "INR").unwrap();
    assert_eq!(selling::wrong_refund(13_450.0, &paid, &paid), None);
    assert_eq!(
        said(selling::wrong_refund(13_451.0, &paid, &paid)),
        ["amount: They paid ₹13,450. You can't refund more than that."]
    );
    let left = Money::of(12_850.0, "INR").unwrap();
    assert_eq!(
        said(selling::wrong_refund(13_450.0, &paid, &left)),
        ["amount: ₹12,850 is left. You can't refund more than that."]
    );
}

#[test]
fn an_address_in_one_line() {
    let read = |line: &str| {
        let to = crate::DeliverTo::of_line(line, "Dana Wells");
        [to.address, to.city, to.state, to.pin]
    };
    let whole = ["14 Lake View Road", "Bengaluru", "Karnataka", "560042"];
    assert_eq!(
        read("14 Lake View Road, Bengaluru, Karnataka 560042"),
        whole
    );
    assert_eq!(
        read("Dana Wells, 14 Lake View Road, Bengaluru - 560 042, karnataka, India"),
        whole
    );
    assert_eq!(
        read("14 Lake View Road\nBengaluru Karnataka\n560042"),
        whole
    );
    let delhi = ["Flat 2, 7 Ring Road", "Delhi", "Delhi", "110001"];
    assert_eq!(read("Flat 2, 7 Ring Road, Delhi, Delhi 110001"), delhi);
    let known = ["14 Lake View Road, 9000000032", "", "", ""];
    assert_eq!(read("14 Lake View Road, 9000000032"), known);
}

#[test]
fn accounts_and_details() {
    let account = accounts::NewAccount {
        name: "Online orders",
        upi_id: Some("shop@bank"),
        merchant_code: "5712",
        purpose_code: "00",
    };
    assert!(accounts::check_account(&account, false).is_empty());
    let wrong = accounts::NewAccount {
        upi_id: Some("shop"),
        merchant_code: "57",
        ..account
    };
    assert_eq!(
        said(accounts::check_account(&wrong, true)),
        [
            "name: You already have one with this name.",
            "upi_id: A UPI ID looks like name@bank.",
            "merchant_code: The code has 4 digits.",
        ]
    );
    let details = read(json!({"legal_name": "A", "kind": "Private company"}));
    let wrong = said(selling::check_details(&details));
    assert!(wrong.contains(&"legal_name: Use at least 2 characters.".to_string()));
    assert!(wrong.contains(&"care.phone: Enter the mobile number.".to_string()));
}

#[test]
fn us_numbers() {
    for phone in ["+1 415 555 0100", "+12125550100"] {
        assert!(address::is_us_phone(phone), "{phone}");
    }
    // Toronto, Jamaica and India.
    for phone in ["+1 416 555 0100", "+18765550100", "+91 90000 12345"] {
        assert!(!address::is_us_phone(phone), "{phone}");
    }
}

#[test]
fn a_phone_number_of_a_record_is_brought_into_one_form() {
    let own = "+91 90000 00001";
    for (written, whole) in [
        ("+91 98200-11223", Some("+919820011223")),
        ("0091 98200 11223", Some("+919820011223")),
        ("098200 11223", Some("+919820011223")),
        ("(98200) 11223", Some("+919820011223")),
        ("91 98200 11223", Some("+919820011223")),
        ("+1 212 555 0142", Some("+12125550142")),
        ("212 555", None),
        ("98200 11223 ext. 4", None),
        ("", None),
    ] {
        assert_eq!(
            address::full_phone(written, own).as_deref(),
            whole,
            "{written}"
        );
    }
}
