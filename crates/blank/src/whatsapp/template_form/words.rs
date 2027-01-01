//! Where the words of each field stand in a template. A field is known by the name that the
//! rules have for it, such as `body`.

use blank_whatsapp::{Header, Template};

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
        _ => return None,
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
        _ => return,
    };
    *field = words;
}
