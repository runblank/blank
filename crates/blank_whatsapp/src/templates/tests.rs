//! A template goes to Meta and comes back the same.

use serde_json::{Map, Value, json};

use crate::{ButtonKind, Category, CodeText, Header, Template, TemplateButton, TemplateKind};

use super::{TemplateAtMeta, TemplateIds, TemplateState};

fn back(mut sent: Value) -> TemplateAtMeta {
    sent["id"] = "1".into();
    sent["status"] = "APPROVED".into();
    sent["last_updated_time"] = 1_798_783_200.into();
    TemplateAtMeta::read(&sent).expect("a template")
}

fn template() -> Template {
    let mut offer = TemplateButton::new(ButtonKind::Website, "See the offer");
    offer.value = "https://shop.example/offers/".to_string();
    offer.sample = "https://shop.example/offers/new-year".to_string();
    offer.dynamic = true;
    let mut code = TemplateButton::new(ButtonKind::CopyCode, "Copy offer code");
    code.value = "NEWYEAR10".to_string();
    let mut phone = TemplateButton::new(ButtonKind::PhoneNumber, "Call us");
    phone.value = "+919000012345".to_string();
    let sample = |name: &str, value: &str| (name.to_string(), value.to_string());
    Template {
        name: "new_year_code".to_string(),
        language: "English (UK)".to_string(),
        header: Header::Text {
            text: "A gift for {{1}}".to_string(),
        },
        header_samples: [sample("1", "Alex")].into(),
        body: "Code {{2}} takes {{1}} off any order.".to_string(),
        samples: [sample("1", "10%"), sample("2", "NEWYEAR10")].into(),
        footer: "Not interested? Tap Stop promotions".to_string(),
        buttons: vec![
            TemplateButton::new(ButtonKind::Reply, "Book a visit"),
            TemplateButton::new(ButtonKind::StopPromotions, "Stop promotions"),
            offer,
            code,
            phone,
        ],
        deliver_within: Some(86_400),
        ..Template::default()
    }
}

#[test]
fn a_template_comes_back_as_it_went() {
    let template = template();
    let sent = template.for_review(&TemplateIds::default()).expect("JSON");
    assert_eq!(sent["language"], "en_GB");
    // The samples go by the number of the variable, not by where it stands.
    let body = &sent["components"][1]["example"]["body_text"];
    assert_eq!(*body, json!([["10%", "NEWYEAR10"]]));
    let read = back(sent);
    assert!(read.template == template);
    assert!(read.state == TemplateState::Active && read.why.is_none());
}

#[test]
fn a_login_code_has_metas_own_words() {
    let template = Template {
        category: Category::Authentication,
        kind: TemplateKind::CopyCode,
        code: CodeText {
            security: false,
            expires_minutes: Some(5),
            button: "Copy".to_string(),
        },
        ..template()
    };
    let sent = template.for_review(&TemplateIds::default()).expect("JSON");
    assert!(sent["components"][0].get("text").is_none());
    let read = back(sent).template;
    assert!(read.code == template.code && read.kind == TemplateKind::CopyCode);
    assert!(read.buttons.is_empty());
}

#[test]
fn a_file_at_the_top_has_to_be_uploaded_first() {
    let template = Template {
        header: Header::Image { file: None },
        ..template()
    };
    assert!(template.for_review(&TemplateIds::default()).is_none());
    let ids = TemplateIds {
        file: Some("4::aW"),
        ..TemplateIds::default()
    };
    let read = back(template.for_review(&ids).expect("JSON"));
    assert_eq!(read.files["header.file"], "4::aW");
    assert!(matches!(read.template.header, Header::Image { .. }));
}

/// Meta's own example for each special kind, in the capitals in which it lists them.
#[test]
fn the_special_kinds_go_and_come_back_as_meta_shows_them() {
    let examples: Map<String, Value> =
        serde_json::from_str(include_str!("examples.json")).expect("JSON");
    for (kind, example) in examples {
        let read = back(example.clone());
        assert_eq!(read.template.kind.name(), kind);
        let cards = (0..).map_while(|place| read.files.get(&format!("kind.cards.{place}.file")));
        let cards: Vec<String> = cards.cloned().collect();
        let ids = TemplateIds {
            file: read.files.get("header.file").map(String::as_str),
            cards: &cards,
            ..TemplateIds::default()
        };
        let sent = read.template.for_review(&ids).expect("JSON");
        assert_eq!(sent, example, "{kind}");
    }
}
