//! The values a template takes when it is sent: a field for each, and the template with them
//! in their places.

use std::collections::BTreeMap;

use blank_whatsapp::{
    ButtonKind, Header, Refusal, Template,
    rules::{
        template::LONGEST_CODE,
        text::{variables, written},
    },
};

use crate::whatsapp::parts::ValueSlot;

/// What a value is kept under. A variable of the message has its own number or name.
fn header_key(variable: &str) -> String {
    format!("header:{variable}")
}

fn button_key(place: usize) -> String {
    format!("button:{place}")
}

/// A field for each value of `template`, with its sample in it: the variables of the header
/// and of the message, the end of an address and the code of an offer.
///
/// What only a special kind takes, such as the day an offer ends, belongs here too.
pub fn template_slots(template: &Template) -> Vec<ValueSlot> {
    let header = match &template.header {
        Header::Text { text } => variables(text),
        _ => Vec::new(),
    };
    let sample = |samples: &BTreeMap<String, String>, variable: &String| {
        samples.get(variable).cloned().unwrap_or_default()
    };
    let mut slots: Vec<ValueSlot> = Vec::new();
    slots.extend(header.iter().map(|variable| ValueSlot {
        key: header_key(variable),
        label: format!("Header {}", written(variable)).into(),
        sample: sample(&template.header_samples, variable),
        ..ValueSlot::default()
    }));
    let before = if header.is_empty() { "" } else { "Body " };
    slots.extend(variables(&template.body).iter().map(|variable| ValueSlot {
        key: variable.clone(),
        label: format!("{before}{}", written(variable)).into(),
        sample: sample(&template.samples, variable),
        ..ValueSlot::default()
    }));
    for (place, button) in template.buttons.iter().enumerate() {
        let (label, sample, max) = match button.kind {
            ButtonKind::Website if button.dynamic => {
                let end = button.sample.strip_prefix(&button.value);
                let end = end.unwrap_or(&button.sample).to_string();
                (format!("Website URL {}", written("1")), end, None)
            }
            ButtonKind::CopyCode => (
                "Offer code".to_string(),
                button.value.clone(),
                Some(LONGEST_CODE),
            ),
            _ => continue,
        };
        slots.push(ValueSlot {
            key: button_key(place),
            label: label.into(),
            sample,
            max,
            ..ValueSlot::default()
        });
    }
    slots
}

/// The same template with `values` in place of its samples.
pub fn template_with(template: &Template, values: &BTreeMap<String, String>) -> Template {
    let mut filled = template.clone();
    if let Header::Text { text } = &template.header {
        for variable in variables(text) {
            if let Some(value) = values.get(&header_key(&variable)) {
                filled.header_samples.insert(variable, value.clone());
            }
        }
    }
    for variable in variables(&template.body) {
        if let Some(value) = values.get(&variable) {
            filled.samples.insert(variable, value.clone());
        }
    }
    for (place, button) in filled.buttons.iter_mut().enumerate() {
        let Some(value) = values.get(&button_key(place)) else {
            continue;
        };
        if button.kind == ButtonKind::CopyCode {
            button.value = value.clone();
        } else {
            button.sample = format!("{}{value}", button.value);
        }
    }
    filled
}

/// What is missing among `values`. Every value has to be there, or Meta refuses the message.
pub fn missing_values(slots: &[ValueSlot], values: &BTreeMap<String, String>) -> Vec<Refusal> {
    let empty = |slot: &&ValueSlot| {
        let value = values.get(&slot.key);
        !slot.optional && value.is_none_or(|value| value.trim().is_empty())
    };
    let missing = slots.iter().filter(empty);
    missing
        .map(|slot| Refusal::empty(slot.key.clone(), "This can't be empty."))
        .collect()
}

/// Puts the first name of the person who gets it into the greeting, such as `Hi {{1}},`.
/// What the other variables stand for, nobody can tell, so they keep their samples.
pub fn greet(slots: &mut [ValueSlot], template: &Template, name: &str) {
    let header = match &template.header {
        Header::Text { text } => greeted(text).map(header_key),
        _ => None,
    };
    let greeted = [header, greeted(&template.body).map(str::to_string)];
    for key in greeted.into_iter().flatten() {
        // A number is never somebody's name.
        let mut slots = slots.iter_mut();
        let slot = slots.find(|slot| slot.key == key && !slot.sample.contains(char::is_numeric));
        if let Some(slot) = slot {
            slot.sample = name.to_string();
        }
    }
}

/// The variable that follows one single word at the start of `text` and ends with a comma or
/// an exclamation mark.
fn greeted(text: &str) -> Option<&str> {
    let (greeting, rest) = text.trim_start().split_once("{{")?;
    let (variable, rest) = rest.split_once("}}")?;
    let word = greeting.trim_end();
    let one_word = !word.is_empty() && !word.contains(char::is_whitespace);
    let ends = rest.starts_with([',', '!', '\n']);
    (one_word && word.len() < greeting.len() && ends).then_some(variable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_greeting_gets_the_name() {
        assert_eq!(greeted("Hi {{1}}, your visit is on {{2}}."), Some("1"));
        assert_eq!(greeted("Hola {{first_name}}!"), Some("first_name"));
        assert_eq!(greeted("नमस्ते {{1}}, बिल {{2}}"), Some("1"));
        assert_eq!(greeted("Your code {{1}}, for today"), None);
        assert_eq!(greeted("Invoice {{1}} is due"), None);
        assert_eq!(greeted("{{1}}, hello"), None);
    }
}
