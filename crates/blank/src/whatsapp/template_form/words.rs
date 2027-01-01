//! Where the words of each field stand in a template. A field is known by the name that the
//! rules have for it, such as `body` or `buttons.0.text`.

use blank_whatsapp::{Header, Template, TemplateButton};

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
        "header.text" => match &template.header {
            Header::Text { text } => text,
            _ => return None,
        },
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
        "header.text" => match &mut template.header {
            Header::Text { text } => text,
            _ => return,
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
