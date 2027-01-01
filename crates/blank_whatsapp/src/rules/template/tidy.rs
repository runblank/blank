//! What Blank puts right by itself: the small fixes the form offers, and the order of buttons.

use std::collections::BTreeMap;

use crate::{
    ButtonKind, CodeText, Fix, Header, Template,
    rules::text::{replace_brackets, variables, written},
};

use super::{HeaderKind, keeps};

/// The footer a template gets with a button that stops promotions.
pub const STOP_FOOTER: &str = "Not interested? Tap Stop promotions";

/// Gives the variables other names, in the order they first stand in, and takes the samples
/// along.
pub fn rename_variables(
    text: &str,
    samples: &BTreeMap<String, String>,
    name: impl Fn(usize) -> String,
) -> (String, BTreeMap<String, String>) {
    let old = variables(text);
    let place = |variable: &str| old.iter().position(|known| known == variable);
    let renamed = replace_brackets(text, |variable| {
        written(&place(variable).map_or_else(|| variable.to_string(), &name))
    });
    let samples = old
        .iter()
        .enumerate()
        .filter_map(|(place, old)| Some((name(place), samples.get(old)?.clone())))
        .collect();
    (renamed, samples)
}

fn number(place: usize) -> String {
    (place + 1).to_string()
}

/// Puts one mistake right, in the field its refusal names.
pub fn fix(template: &mut Template, at: &str, fix: Fix) {
    match fix {
        Fix::Renumber if at == "body" => {
            (template.body, template.samples) =
                rename_variables(&template.body, &template.samples, number);
        }
        Fix::Renumber => {
            if let Header::Text { text } = &mut template.header {
                (*text, template.header_samples) =
                    rename_variables(text, &template.header_samples, number);
            }
        }
        Fix::RemoveEmptyLines => template.body = one_empty_line(&template.body),
        Fix::AddHttps => {
            let button = at
                .strip_prefix("buttons.")
                .and_then(|rest| rest.split('.').next())
                .and_then(|place| place.parse::<usize>().ok())
                .and_then(|place| template.buttons.get_mut(place));
            if let Some(button) = button {
                button.value = format!("https://{}", button.value.trim());
            }
        }
    }
}

/// Whether two empty lines or more stand one after the other.
pub(super) fn has_empty_lines(text: &str) -> bool {
    one_empty_line(text) != text
}

/// The text with one empty line where there are more.
fn one_empty_line(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\n') {
        kept.push_str(&rest[..at]);
        // Line breaks with nothing but spaces between them belong together.
        let (mut breaks, mut end) = (0, at);
        while let Some(blank) = rest[end..].find(|letter| !matches!(letter, ' ' | '\t'))
            && rest[end + blank..].starts_with('\n')
        {
            breaks += 1;
            end += blank + 1;
        }
        kept.push_str(if breaks > 2 { "\n\n" } else { &rest[at..end] });
        rest = &rest[end..];
    }
    kept + rest
}

/// Brings a template into the shape the form keeps it in: replies stand together, a button that
/// stops promotions brings its footer, and a kind has only the parts it can have.
pub fn settle(template: &mut Template) {
    let keeps = keeps(&template.kind, template.category);
    if !keeps.buttons {
        template.buttons.clear();
    }
    if let Some(first) = template
        .buttons
        .first()
        .map(|button| button.kind.is_reply())
    {
        template
            .buttons
            .sort_by_key(|button| button.kind.is_reply() != first);
    }
    for button in &mut template.buttons {
        if let Some(text) = button.kind.own_text() {
            button.text = text.to_string();
        }
    }
    if !keeps.footer {
        template.footer.clear();
    } else if template
        .buttons
        .iter()
        .any(|button| button.kind == ButtonKind::StopPromotions)
    {
        template.footer = STOP_FOOTER.to_string();
    }
    if !keeps.headers.contains(&HeaderKind::of(&template.header)) {
        let first = keeps.headers.first().copied();
        template.header = first.unwrap_or(HeaderKind::None).empty();
        template.header_samples.clear();
    }
}

impl HeaderKind {
    /// A header of this kind with nothing in it.
    fn empty(self) -> Header {
        match self {
            HeaderKind::None => Header::None,
            HeaderKind::Text => Header::Text {
                text: String::new(),
            },
            HeaderKind::Image => Header::Image { file: None },
            HeaderKind::Video => Header::Video { file: None },
            HeaderKind::Gif => Header::Gif { file: None },
            HeaderKind::Document => Header::Document { file: None },
            HeaderKind::Location => Header::Location { place: None },
        }
    }

    pub fn of(header: &Header) -> HeaderKind {
        match header {
            Header::None => HeaderKind::None,
            Header::Text { .. } => HeaderKind::Text,
            Header::Image { .. } => HeaderKind::Image,
            Header::Video { .. } => HeaderKind::Video,
            Header::Gif { .. } => HeaderKind::Gif,
            Header::Document { .. } => HeaderKind::Document,
            Header::Location { .. } => HeaderKind::Location,
        }
    }
}

/// The message with its variables numbered, to find another template that says the same.
pub fn plain_body(body: &str) -> String {
    let (numbered, _) = rename_variables(body, &BTreeMap::new(), number);
    numbered.trim().to_string()
}

/// Meta's own words for a login code: the message and the footer.
pub fn login_text(code: &CodeText) -> (String, String) {
    let mut body = "*{{1}}* is your verification code.".to_string();
    if code.security {
        body.push_str(" For your security, do not share this code.");
    }
    let footer = code.expires_minutes.map_or_else(String::new, |minutes| {
        format!("This code expires in {minutes} minutes.")
    });
    (body, footer)
}
