use std::collections::HashMap;

use serde_json::{Value, json};

use super::{FlowInside, flow_mistakes, in_words};
use crate::{Answered, Flow, FlowAnswer};

/// Two screens that ask one question twice and for more files than Meta takes.
fn visit() -> Flow {
    serde_json::from_value(json!({
        "name": "Visit",
        "answers_go_to": "Jobs",
        "text": "Please fill in this form.",
        "label": "Visit",
        "screens": [
            { "title": "Where", "button": "Continue", "parts": [
                { "kind": "image", "ask": "whatsapp/a/door.png" },
                { "kind": "large heading", "ask": "Where do we go?" },
                { "kind": "short answer", "ask": "Größe", "takes": "number", "helper": "In cm",
                  "must": true, "column": "Size" },
                { "kind": "photos", "ask": "Photos", "up_to": 8, "column": "Photos" },
            ] },
            { "title": "When", "button": "Send", "parts": [
                { "kind": "calendar", "ask": "Day", "column": "Day" },
                { "kind": "calendar", "ask": "Day" },
                { "kind": "multiple choice", "ask": "Time", "options": ["Morning", "Evening"] },
                { "kind": "documents", "ask": "Plans", "up_to": 8, "must": true },
            ] },
        ],
    }))
    .unwrap()
}

fn at_meta(flow: &Flow) -> Value {
    let picture = ("whatsapp/a/door.png".to_string(), "iVBO".to_string());
    flow.for_meta(&HashMap::from([picture])).unwrap()
}

#[test]
fn a_flow_comes_back_from_meta_as_it_went() {
    let flow = visit();
    let sent = at_meta(&flow);
    let mut back = FlowInside::read(&sent).unwrap();
    back.keep_columns(&flow.screens);
    assert!(!back.more);
    assert_eq!(back.asked, flow.asked());

    let mut expected = flow.screens;
    expected[0].parts[0].ask = "iVBO".to_string();
    // Meta takes ten files in all.
    expected[1].parts[3].up_to = Some(2);
    assert_eq!(back.screens, expected);

    // Every question is sent at the end, also the one that is asked twice.
    let children = &sent["screens"][1]["layout"]["children"];
    let all = &children[4]["on-click-action"]["payload"];
    assert_eq!(all.as_object().unwrap().len(), 6);
    let photos = sent["screens"][0]["layout"]["children"][3]["name"].as_str();
    let photos = photos.unwrap();
    assert_eq!(all[photos], format!("${{screen.SCREEN_A.form.{photos}}}"));
}

#[test]
fn what_blank_does_not_know_is_noticed() {
    let mut sent = at_meta(&visit());
    sent["screens"][1]["layout"]["children"][0]["min-date"] = "2027-01-01".into();
    assert!(FlowInside::read(&sent).unwrap().more);

    let mut sent = at_meta(&visit());
    let link = json!({ "type": "EmbeddedLink", "text": "Prices" });
    sent["screens"][0]["layout"]["children"][1] = link;
    let inside = FlowInside::read(&sent).unwrap();
    assert!(inside.more);
    assert_eq!(inside.screens[0].parts.len(), 3);
}

#[test]
fn answers_stand_in_the_words_and_the_order_of_the_flow() {
    let flow = visit();
    let asked = flow.asked();
    let mut names: Vec<_> = asked.iter().collect();
    names.sort_by_key(|(_, asked)| asked.place);
    let given = |place: usize, answer| FlowAnswer {
        ask: names[place].0.clone(),
        column: None,
        answer,
    };
    let text = |text: &str| Answered::Text(text.to_string());
    let answers = in_words(
        &asked,
        vec![
            given(4, Answered::Choices(vec!["Evening".to_string()])),
            given(2, text("2027-01-31")),
            given(3, text("")),
            given(0, text("180")),
        ],
    );
    let said = |ask: &str, column: Option<&str>, answer| FlowAnswer {
        ask: ask.to_string(),
        column: column.map(str::to_string),
        answer,
    };
    let day = Answered::Day("2027-01-31".to_string());
    let expected = vec![
        said("Größe", Some("Size"), text("180")),
        said("Day", Some("Day"), day),
        said("Time", None, Answered::Choices(vec!["Evening".to_string()])),
    ];
    assert_eq!(answers, expected);
}

#[test]
fn a_mistake_stands_at_its_part() {
    let wrong = |path: &str| json!({ "message": "Wrong.", "pointers": [{ "path": path }] });
    let said = json!({ "validation_errors": [
        wrong("screens[0].layout.children[2].label"),
        wrong("screens[1].layout.children[2].data-source"),
        wrong("screens[1].layout.children[4].label"),
        wrong("version"),
    ] });
    let found = flow_mistakes(&visit(), &said);
    let places: Vec<_> = found.iter().map(|wrong| wrong.at.as_deref()).collect();
    let expected = [
        Some("screens.0.parts.2.ask"),
        Some("screens.1.parts.2.options"),
        Some("screens.1.button"),
        None,
    ];
    assert_eq!(places, expected);
}
