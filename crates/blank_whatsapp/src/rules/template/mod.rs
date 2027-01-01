//! What Meta allows in a template. Read from Meta's own pages on December 31, 2026 and January 1,
//! 2027; a few rules come from the refusals that large providers report.

mod variables;

use crate::{
    Header, Refusal, Template,
    rules::{
        emoji::has_emoji,
        files::FileRule,
        text::{ASKS_FOR_NUMBERS, asks_for_numbers, has_formatting, too_long},
    },
};

pub const LONGEST_NAME: usize = 512;
pub const LONGEST_HEADER: usize = 60;
pub const LONGEST_BODY: usize = 1024;
pub const LONGEST_FOOTER: usize = 60;
pub const LONGEST_BUTTON: usize = 40;
pub const LONGEST_CODE: usize = 20;
pub const MOST_BUTTONS: usize = 10;
pub const MOST_MINUTES: u32 = 90;

/// Everything wrong with a template, in the order of the form.
pub fn check(template: &Template) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    check_header(template, &mut wrong);
    wrong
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
            wrong.push(Refusal::at(at, ASKS_FOR_NUMBERS).warning());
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
