use serde_json::json;

use super::{flow_mistakes, in_words};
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
