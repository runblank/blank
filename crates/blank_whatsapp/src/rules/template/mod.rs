//! What Meta allows in a template. Read from Meta's own pages on December 31, 2026 and January 1,
//! 2027; a few rules come from the refusals that large providers report.

mod buttons;
mod codes;
mod groups;
mod kinds;
mod shapes;
mod tidy;
mod variables;

use crate::{
    ButtonKind, Category, Fix, Header, Refusal, Template, TemplateKind,
    refusals::templates::no_forms_yet,
    rules::{
        emoji::has_emoji,
        files::FileRule,
        text::{
            ASKS_FOR_NUMBERS, asks_for_numbers, has_formatting, length, thousands, too_long,
            variables,
        },
    },
};

pub use buttons::most_button_text;
pub use codes::{HASH_LENGTH, LONGEST_PACKAGE};
pub use groups::{LONGEST_GROUP_NAME, LONGEST_GROUP_NOTE, check_group};
pub use kinds::{
    FEWEST_CARDS, LONGEST_CARD, LONGEST_CARD_BUTTON, LONGEST_NOTES, LONGEST_OFFER,
    LONGEST_OFFER_CODE, MOST_APPS, MOST_CARDS, MOST_NOTE_LINKS, MOST_QUICK_REPLIES,
};
pub use shapes::*;
pub use tidy::{STOP_FOOTER, fix, login_text, plain_body, rename_variables, settle};

pub const LONGEST_NAME: usize = 512;
pub const LONGEST_HEADER: usize = 60;
pub const LONGEST_BODY: usize = 1024;
pub const LONGEST_FOOTER: usize = 60;
pub const LONGEST_BUTTON: usize = 40;
pub const LONGEST_CODE: usize = 20;
pub const MOST_BUTTONS: usize = 10;
pub const MOST_MINUTES: u32 = 90;

/// What is known beside the template itself. Whoever asks looks it up, so that nobody has to
/// read thousands of templates to check one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known<'a> {
    /// Another template has this name in this language.
    pub name_taken: bool,
    /// The name was deleted less than 30 days ago: the day it is free again, written out.
    pub name_free_on: Option<&'a str>,
    /// Another template in this language with the same message and footer.
    pub same_message: Option<&'a str>,
    /// The names of all published flows. Missing when nobody looked them up.
    pub flows: Option<&'a [String]>,
    /// The names of the flows that Meta stopped.
    pub stopped_flows: &'a [String],
    /// The calling code for phone numbers written without one, such as 91.
    pub country: &'a str,
    /// Meta doesn't let the business use ready templates with a form yet.
    pub no_forms: bool,
}

impl<'a> Known<'a> {
    /// The country a phone number is checked by: the one chosen beside it, or else its own.
    fn country_of(&self, phone: &str, chosen: &'a str) -> &'a str {
        match chosen.is_empty() && !phone.trim().starts_with('+') {
            true => self.country,
            false => chosen,
        }
    }
}

/// Everything wrong with a template, in the order of the form.
pub fn check(template: &Template, known: &Known) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    check_name(template, known, &mut wrong);
    if template.category == Category::Authentication {
        codes::check(template, &mut wrong);
        return wrong;
    }
    // The words of a ready template are Meta's own, and some break the rules for everybody else.
    if template.ready.is_none() {
        check_header(template, &mut wrong);
        check_body(template, known, &mut wrong);
        check_footer(template, &mut wrong);
    } else if known.no_forms
        && template
            .buttons
            .iter()
            .any(|one| one.kind == ButtonKind::Flow)
    {
        wrong.push(no_forms_yet());
    }
    buttons::check(template, known, &mut wrong);
    kinds::check(template, known, &mut wrong);
    buttons::check_computer(template, &mut wrong);
    wrong
}

/// The most characters the message may have.
pub fn most_body(kind: &TemplateKind) -> usize {
    match kind {
        TemplateKind::LimitedOffer(_) => 600,
        TemplateKind::OneProduct => 160,
        _ => LONGEST_BODY,
    }
}

fn check_name(template: &Template, known: &Known, wrong: &mut Vec<Refusal>) {
    let (name, language) = (&template.name, &template.language);
    if name.is_empty() {
        wrong.push(Refusal::empty("name", "Enter a template name."));
    } else if !name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        wrong.push(Refusal::at("name", "Small letters, numbers and _ only."));
    } else if known.name_taken {
        wrong.push(Refusal::at(
            "name",
            format!("{name} already exists in {language}."),
        ));
    } else if let Some(day) = known.name_free_on {
        wrong.push(Refusal::at(
            "name",
            format!(
                "You deleted {name} less than 30 days ago. You can use the name again on {day}."
            ),
        ));
    }
    wrong.extend(too_long("name", name, LONGEST_NAME));
}

fn check_header(template: &Template, wrong: &mut Vec<Refusal>) {
    let Header::Text { text } = &template.header else {
        if let Some(rule) = FileRule::header(&template.header) {
            match template.header.file() {
                None => wrong.push(Refusal::empty("header.file", rule.choose())),
                Some(file) => {
                    wrong.extend(rule.wrong(file).map(|why| Refusal::at("header.file", why)))
                }
            }
        }
        return;
    };
    let at = "header.text";
    if text.trim().is_empty() {
        wrong.push(Refusal::empty(at, "Enter the header text."));
    } else {
        variables::check(at, text, template.variables, wrong);
        if asks_for_numbers(text) {
            wrong.push(
                Refusal::at(at, ASKS_FOR_NUMBERS)
                    .next(LAST_DIGITS)
                    .warning(),
            );
        }
        if variables::count(text) > 1 {
            wrong.push(Refusal::at(at, "A header can have only 1 variable."));
        }
        if has_emoji(text) {
            wrong.push(Refusal::at(at, "A header can't have emojis."));
        }
        if has_formatting(&variables::without(text)) {
            wrong.push(Refusal::at(
                at,
                "A header can't have bold, italic or other formatting.",
            ));
        }
        wrong.extend(too_long(at, text, LONGEST_HEADER));
    }
    variables::check_samples("header_samples", text, &template.header_samples, wrong);
}

/// For an agent whose template asks for a whole number of a card, an account or an ID.
const LAST_DIGITS: &str = "ask for the last 4 digits, or leave it out";

fn check_body(template: &Template, known: &Known, wrong: &mut Vec<Refusal>) {
    let (at, body) = ("body", &template.body);
    if body.trim().is_empty() {
        wrong.push(Refusal::empty(at, "Enter the message."));
        return;
    }
    let fine = variables::check(at, body, template.variables, wrong);
    let mut no = |why: &str, next: &str| wrong.push(Refusal::at(at, why).next(next));
    let core = variables::core(body);
    if core.starts_at_variable {
        no("A message can't start with a variable.", "words before it");
    }
    if core.ends_at_variable {
        no("A message can't end with a variable.", "words after it");
    }
    if core.side_by_side {
        no(
            "Put at least one word between two variables.",
            "words between them",
        );
    }
    if tidy::has_empty_lines(body) {
        wrong.push(
            Refusal::at(at, "Leave only 1 empty line between paragraphs.")
                .fix(Fix::RemoveEmptyLines),
        );
    }
    if body.contains('\t') || body.contains("     ") {
        wrong.push(Refusal::at(at, "Use up to 4 spaces in a row and no tabs."));
    }
    let names = variables(body);
    if fine && !names.is_empty() && variables::words(body) < 2 * names.len() + 1 {
        wrong.push(
            Refusal::at(
                at,
                "Meta may reject this. It has a lot of variables for such a short message.",
            )
            .warning(),
        );
    }
    if let Some(other) = known.same_message {
        wrong.push(Refusal::at(
            at,
            format!("{other} already has this message and footer. Meta rejects duplicates."),
        ));
    }
    if asks_for_numbers(body) {
        wrong.push(
            Refusal::at(at, ASKS_FOR_NUMBERS)
                .next(LAST_DIGITS)
                .warning(),
        );
    }
    let most = most_body(&template.kind);
    if length(body) > most {
        let most = thousands(most as u64);
        wrong.push(Refusal::at(
            at,
            match template.kind {
                TemplateKind::LimitedOffer(_) => format!("An offer can have {most} characters."),
                TemplateKind::OneProduct => format!("This kind can have {most} characters."),
                _ => format!("Up to {most} characters."),
            },
        ));
    }
    variables::check_samples("samples", body, &template.samples, wrong);
}

fn check_footer(template: &Template, wrong: &mut Vec<Refusal>) {
    let (at, footer) = ("footer", &template.footer);
    if footer.contains("{{") || footer.contains("}}") {
        wrong.push(Refusal::at(at, "A footer can't have variables."));
    }
    if has_emoji(footer) {
        wrong.push(Refusal::at(at, "A footer can't have emojis."));
    }
    wrong.extend(too_long(at, footer, LONGEST_FOOTER));
}

#[cfg(test)]
mod tests;
