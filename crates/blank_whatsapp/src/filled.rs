//! Puts values into a template: the message as one person gets it.

use std::collections::BTreeMap;

use crate::{
    ButtonKind, Header, Location, SentButton, SentTemplate, Template, TemplateKind,
    rules::{
        place::{Place, read_place},
        text::replace_brackets,
    },
};

impl Template {
    /// The message with these values in it. They are checked before, by `rules::values`; what
    /// is missing all the same stays as it stands in the template.
    pub fn filled(&self, values: &BTreeMap<String, String>) -> SentTemplate {
        let values: BTreeMap<String, String> = values
            .iter()
            .map(|(key, value)| (key.clone(), on_one_line(value)))
            .collect();
        let values = Values(&values);
        SentTemplate {
            name: self.name.clone(),
            language: self.language.clone(),
            category: self.category,
            header: self.filled_header(&values),
            body: values.put_into(&self.body, ""),
            footer: self.footer.clone(),
            buttons: self.filled_buttons(&values),
            special: None,
            values: values.0.clone(),
        }
    }

    fn filled_header(&self, values: &Values) -> Header {
        match &self.header {
            Header::Text { text } => Header::Text {
                text: values.put_into(text, "header."),
            },
            Header::Location { .. } => Header::Location {
                place: values.place(),
            },
            other => other.clone(),
        }
    }

    fn filled_buttons(&self, values: &Values) -> Vec<SentButton> {
        let button = |kind, text: &str, value: String| SentButton {
            kind,
            text: text.to_string(),
            value,
        };
        let code = |text: &str| button(ButtonKind::CopyCode, text, values.owned("1"));
        match &self.kind {
            TemplateKind::CopyCode => return vec![code(&self.code.button)],
            TemplateKind::OneTap(apps) | TemplateKind::ZeroTap(apps) => {
                return vec![code(&apps.label)];
            }
            TemplateKind::LimitedOffer(offer) => {
                let ends = if offer.dynamic {
                    values.of("button.0")
                } else {
                    ""
                };
                let address = format!("{}{ends}", offer.address);
                let copy = ButtonKind::CopyCode.own_text().unwrap_or_default();
                return vec![
                    button(ButtonKind::CopyCode, copy, values.owned("code")),
                    button(ButtonKind::Website, &offer.label, address),
                ];
            }
            TemplateKind::CheckoutButton { quick_replies } => {
                let replies = quick_replies.iter();
                return replies
                    .map(|reply| button(ButtonKind::Reply, reply, String::new()))
                    .collect();
            }
            _ => {}
        }
        let buttons = self.buttons.iter().enumerate();
        buttons
            .map(|(place, one)| {
                let value = match one.kind {
                    ButtonKind::CopyCode => values.owned("code"),
                    ButtonKind::Website if one.dynamic => {
                        format!("{}{}", one.value, values.of(&format!("button.{place}")))
                    }
                    _ => one.value.clone(),
                };
                button(one.kind, &one.text, value)
            })
            .collect()
    }
}

/// The values by their names.
struct Values<'a>(&'a BTreeMap<String, String>);

impl Values<'_> {
    fn of(&self, key: &str) -> &str {
        self.0.get(key).map_or("", String::as_str)
    }

    fn owned(&self, key: &str) -> String {
        self.of(key).to_string()
    }

    /// A text with its variables filled in. Those of a header have their place before the name.
    fn put_into(&self, text: &str, before: &str) -> String {
        replace_brackets(text, |name| {
            let value = self.0.get(&format!("{before}{name}"));
            value.map_or_else(|| crate::rules::text::written(name), String::clone)
        })
    }

    fn place(&self) -> Option<Location> {
        let Some(Place::Point(latitude, longitude)) = read_place(self.of("header.place")) else {
            return None;
        };
        Some(Location {
            name: self.owned("header.name"),
            address: self.owned("header.address"),
            latitude,
            longitude,
        })
    }
}

/// Meta takes no line breaks, no tabs and no more than four spaces in a row inside a value.
fn on_one_line(value: &str) -> String {
    let lines = value.split(['\n', '\r', '\t']).map(str::trim);
    let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    let mut value = lines.join(" ");
    while value.contains("     ") {
        value = value.replace("     ", " ");
    }
    value
}
