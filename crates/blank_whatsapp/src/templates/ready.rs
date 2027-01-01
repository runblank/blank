//! Meta's library of ready templates.

use std::{cmp::Reverse, collections::BTreeMap};

use serde_json::Value;

use crate::{
    ButtonKind, Category, Header, ReadyTemplate, Template, TemplateButton,
    rules::template::HeaderKind,
};

use super::from_meta::language;

/// What a ready template takes that carries the link to a group.
pub const TAKES_GROUP: &str = "GROUP_ID";

/// A template of the library.
#[derive(Clone, PartialEq)]
pub struct ReadyAtMeta {
    /// As a form starts with it. The addresses and phone numbers behind its buttons are
    /// missing, because they are the business's own.
    pub template: Template,
    /// Meta's words for what it is about and for whom.
    pub topic: String,
    pub use_case: String,
    pub industries: Vec<String>,
}

impl ReadyAtMeta {
    /// Reads one template of the library.
    pub fn read(said: &Value) -> Option<ReadyAtMeta> {
        let text = |name: &str| said[name].as_str().unwrap_or_default();
        let list = |name: &str| said[name].as_array().into_iter().flatten();
        let (name, body) = (text("name"), text("body"));
        if name.is_empty() || body.is_empty() {
            return None;
        }
        // Its variables are numbers, and what belongs to them stands in their order.
        let of_each = |given: &str| -> BTreeMap<String, String> {
            let given = list(given).map(|one| one.as_str().unwrap_or_default().to_string());
            (1..)
                .map(|place: u32| place.to_string())
                .zip(given)
                .collect()
        };
        let header = match text("header_type") {
            "DOCUMENT" => Header::Document { file: None },
            "IMAGE" => Header::Image { file: None },
            "VIDEO" => Header::Video { file: None },
            _ if text("header").is_empty() => Header::None,
            _ => Header::Text {
                text: text("header").to_string(),
            },
        };
        Some(ReadyAtMeta {
            template: Template {
                name: name.to_string(),
                language: language(text("language")),
                category: Category::read(text("category"))?,
                header,
                body: body.to_string(),
                samples: of_each("body_params"),
                footer: text("footer").to_string(),
                buttons: list("buttons").filter_map(button).collect(),
                ready: Some(name.to_string()),
                ready_types: of_each("body_param_types"),
                ..Template::default()
            },
            topic: words(text("topic")),
            use_case: words(text("usecase")),
            industries: list("industry")
                .filter_map(Value::as_str)
                .map(words)
                .collect(),
        })
    }

    /// Whether a template still says what Meta wrote. Only then it needs no review. The file at
    /// its top and what is behind its buttons are the business's own.
    pub fn is_unchanged(&self, template: &Template) -> bool {
        let says = |template: &Template| {
            let header = match &template.header {
                Header::Text { text } => text.trim().to_string(),
                _ => String::new(),
            };
            let of_buttons =
                |button: &TemplateButton| (button.kind, button.text.trim().to_string());
            let buttons: Vec<_> = template.buttons.iter().map(of_buttons).collect();
            let texts = [&template.body, &template.footer].map(|text| text.trim().to_string());
            let header = (HeaderKind::of(&template.header), header);
            (template.category, header, texts, buttons)
        };
        says(&self.template) == says(template)
    }

    /// The same for an agent.
    fn found(&self) -> ReadyTemplate {
        ReadyTemplate {
            name: self.template.name.clone(),
            text: self.template.body.clone(),
            takes: self.template.ready_types.clone(),
        }
    }
}

fn button(said: &Value) -> Option<TemplateButton> {
    let kind = match said["type"].as_str()? {
        "URL" => ButtonKind::Website,
        "PHONE_NUMBER" => ButtonKind::PhoneNumber,
        "QUICK_REPLY" => ButtonKind::Reply,
        "FLOW" => ButtonKind::Flow,
        "VOICE_CALL" => ButtonKind::WhatsAppCall,
        _ => return None,
    };
    let text = said["text"].as_str().unwrap_or_default();
    Some(TemplateButton::new(kind, text))
}

/// Meta's code for a topic, a use case or an industry as words, such as `Order management`.
fn words(code: &str) -> String {
    let words = code.to_lowercase().replace("e_commerce", "e-commerce");
    let words = words.replace('_', " ");
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// The ready templates that fit these words best, at most so many.
pub fn best_ready(
    all: &[ReadyAtMeta],
    words: &str,
    topic: Option<&str>,
    most: usize,
) -> Vec<ReadyTemplate> {
    // What a template is about counts more than the words of its message.
    let texts: Vec<[String; 2]> = all
        .iter()
        .map(|ready| {
            let name = ready.template.name.replace('_', " ");
            let about = format!("{name} {} {}", ready.topic, ready.use_case);
            [about, ready.template.body.clone()].map(|text| text.to_lowercase())
        })
        .collect();
    let words = words.to_lowercase();
    let telling: Vec<&str> = words
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| word.chars().count() > 2)
        // `payments` finds `payment` too.
        .map(|word| word.strip_suffix('s').unwrap_or(word))
        // A word that most of them have says nothing, such as `your`.
        .filter(|word| {
            let has = |text: &&[String; 2]| text.iter().any(|text| text.contains(word));
            2 * texts.iter().filter(has).count() <= all.len()
        })
        .collect();
    let topic = topic.map(|topic| topic.trim().replace('_', " "));
    let mut fits: Vec<(usize, &ReadyAtMeta)> = all
        .iter()
        .zip(&texts)
        .filter(|(ready, _)| {
            let of_it = [&ready.topic, &ready.use_case];
            topic
                .as_ref()
                .is_none_or(|topic| of_it.iter().any(|name| name.eq_ignore_ascii_case(topic)))
        })
        .map(|(ready, [about, body])| {
            let points = telling.iter().map(|word| {
                3 * usize::from(about.contains(word)) + usize::from(body.contains(word))
            });
            (points.sum(), ready)
        })
        .filter(|(points, _)| *points > 0 || words.trim().is_empty())
        .collect();
    fits.sort_by_key(|(points, _)| Reverse(*points));
    let best = fits.into_iter().take(most);
    best.map(|(_, ready)| ready.found()).collect()
}
