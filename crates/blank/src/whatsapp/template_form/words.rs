//! Where the words of each field stand in a template. A field is known by the name that the
//! rules have for it, such as `body` or `buttons.0.text`.

use blank_whatsapp::{Header, Template, TemplateButton};

use super::kind_words::{OF_KIND, words_of};

/// The field for the minutes after which a login code expires.
pub const MINUTES: &str = "code.expires_minutes";

/// The name of a field of the button at `place`.
pub fn of_button(place: usize, field: &str) -> String {
    format!("buttons.{place}.{field}")
}

/// What the template says in the field `at`. `None` when it has no such field now.
pub fn read(template: &Template, at: &str) -> Option<String> {
    let words = match at {
        "name" => &template.name,
        "body" => &template.body,
        "footer" => &template.footer,
        "code.button" => &template.code.button,
        "header.text" => match &template.header {
            Header::Text { text } => text,
            _ => return None,
        },
        MINUTES => {
            let minutes = template.code.expires_minutes?;
            return Some(match minutes {
                0 => String::new(),
                minutes => minutes.to_string(),
            });
        }
        _ if at.starts_with(OF_KIND) => {
            return words_of(&mut template.kind.clone(), at).cloned();
        }
        _ => {
            let (place, field) = button_field(at)?;
            let button = template.buttons.get(place)?;
            match field {
                "text" => &button.text,
                "value" => &button.value,
                "sample" => &button.sample,
                _ => return None,
            }
        }
    };
    Some(words.clone())
}

/// Puts `words` into the field `at`. Does nothing when the template has no such field now.
pub fn write(template: &mut Template, at: &str, words: String) {
    let field = match at {
        "name" => &mut template.name,
        "body" => &mut template.body,
        "footer" => &mut template.footer,
        "code.button" => &mut template.code.button,
        "header.text" => match &mut template.header {
            Header::Text { text } => text,
            _ => return,
        },
        MINUTES => {
            let digits: String = words.chars().filter(char::is_ascii_digit).collect();
            template.code.expires_minutes = Some(digits.parse().unwrap_or(0));
            return;
        }
        _ if at.starts_with(OF_KIND) => match words_of(&mut template.kind, at) {
            Some(words) => words,
            None => return,
        },
        _ => {
            let found = button_field(at)
                .and_then(|(place, field)| Some((template.buttons.get_mut(place)?, field)));
            match found {
                Some((TemplateButton { text, .. }, "text")) => text,
                Some((TemplateButton { value, .. }, "value")) => value,
                Some((TemplateButton { sample, .. }, "sample")) => sample,
                _ => return,
            }
        }
    };
    *field = words;
}

/// The place of a button and its field in a name like `buttons.0.text`.
fn button_field(at: &str) -> Option<(usize, &str)> {
    let (place, field) = at.strip_prefix("buttons.")?.split_once('.')?;
    Some((place.parse().ok()?, field))
}
