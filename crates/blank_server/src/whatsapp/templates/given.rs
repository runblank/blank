//! The parts of a template as an agent writes them.

use std::collections::BTreeMap;

use blank_whatsapp::{
    ButtonKind, Category, PartButton, Refusal, Template, TemplateButton,
    rules::text::{variables, written},
};
use serde_json::{Map, Value, json};

use crate::whatsapp::files::wont_work;

/// Takes the values out whose names begin like this, without that beginning.
pub(super) fn take(
    values: &mut BTreeMap<String, String>,
    begins: &str,
) -> BTreeMap<String, String> {
    let taken = values.extract_if(.., |name, _| name.starts_with(begins));
    taken
        .map(|(name, value)| (name[begins.len()..].to_string(), value))
        .collect()
}

/// A button as an agent writes it. An address with a variable at its end differs for each
/// person, and the sample may be the whole address or only that part of it.
pub(super) fn button(given: PartButton, sample: Option<&String>) -> TemplateButton {
    let mut button = TemplateButton::new(given.kind, given.text);
    button.value = given.value.trim().to_string();
    if given.kind != ButtonKind::Website {
        return button;
    }
    let ends = variables(&button.value).pop().map(|name| written(&name));
    if let Some(address) = ends.and_then(|end| button.value.strip_suffix(&end)) {
        let sample = sample.map(String::as_str).unwrap_or_default().trim();
        button.sample = match sample.is_empty() || sample.starts_with(address) {
            true => sample.to_string(),
            false => format!("{address}{sample}"),
        };
        button.dynamic = true;
        button.value = address.to_string();
    }
    button
}

/// The fields of a special kind. Only what can be chosen for a login code is taken.
pub(super) fn special_kind(template: &mut Template, given: Map<String, Value>) -> Option<Refusal> {
    if template.category != Category::Authentication {
        let kind = given.get("kind").and_then(Value::as_str);
        return Some(wont_work("special", kind.unwrap_or("special")));
    }
    let mut code = json!(template.code);
    for (name, value) in given {
        if let Some(chosen) = code.get_mut(&name) {
            *chosen = value;
        }
    }
    match serde_json::from_value(code) {
        Ok(code) => {
            template.code = code;
            None
        }
        Err(error) => Some(Refusal::at("special", format!("special: {error}"))),
    }
}

/// Names the place of a mistake as an agent writes it.
pub(super) fn as_given(wrong: &mut Refusal) {
    let Some(at) = wrong.at.take() else { return };
    let (first, rest) = at.split_once('.').unwrap_or((&at, ""));
    let sample_of_button = rest.strip_suffix(".sample").filter(|_| first == "buttons");
    wrong.at = Some(match (first, sample_of_button) {
        (_, Some(place)) => format!("samples.button.{place}"),
        ("body", _) => "text".to_string(),
        ("header", _) => "parts.header".to_string(),
        ("header_samples", _) => format!("samples.header.{rest}"),
        ("footer" | "buttons", _) => format!("parts.{at}"),
        ("kind" | "code", _) => format!("special.{rest}"),
        _ => at,
    });
}
