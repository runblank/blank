//! Login codes. They have Meta's own text, so only the time, the buttons and the apps can be wrong.

use crate::{
    CodeApps, Refusal, Template, TemplateKind,
    rules::text::{is_word, length},
};

use super::{
    LONGEST_BUTTON, LONGEST_CARD_BUTTON, MOST_APPS, MOST_MINUTES, buttons::check_text, kinds::push,
};

pub const LONGEST_PACKAGE: usize = 224;
/// A signature hash has neither more nor fewer characters.
pub const HASH_LENGTH: usize = 11;

const NO_PACKAGE: &str = "Enter the package name of your Android app.";

pub(super) fn check(template: &Template, wrong: &mut Vec<Refusal>) {
    let code = &template.code;
    if code
        .expires_minutes
        .is_some_and(|minutes| !(1..=MOST_MINUTES).contains(&minutes))
    {
        wrong.push(Refusal::at(
            "code.expires_minutes",
            format!("Enter 1 to {MOST_MINUTES} minutes."),
        ));
    }
    check_text("code.button", &code.button, LONGEST_BUTTON, wrong);
    match &template.kind {
        TemplateKind::OneTap(apps) => check_apps(apps, false, wrong),
        TemplateKind::ZeroTap(apps) => check_apps(apps, true, wrong),
        _ => {}
    }
}

fn check_apps(code: &CodeApps, zero_tap: bool, wrong: &mut Vec<Refusal>) {
    if code.apps.is_empty() {
        wrong.push(Refusal::empty("kind.apps", NO_PACKAGE));
    } else if code.apps.len() > MOST_APPS {
        let why = format!("Up to {MOST_APPS} apps.");
        wrong.push(Refusal::at("kind.apps", why));
    }
    for (place, app) in code.apps.iter().enumerate() {
        let at = |field: &str| format!("kind.apps.{place}.{field}");
        let (package, hash) = (app.package.trim(), app.hash.trim());
        let why = if package.is_empty() {
            Some(NO_PACKAGE)
        } else {
            (!is_package(package)).then_some("A package name looks like com.example.shop.")
        };
        push(&at("package"), package, why, wrong);
        let why = if hash.is_empty() {
            Some("Enter the signature hash of your app.")
        } else {
            (!is_hash(hash))
                .then_some("A signature hash has 11 characters: letters, numbers, +, / or =.")
        };
        push(&at("hash"), hash, why, wrong);
    }
    check_text("kind.label", &code.label, LONGEST_CARD_BUTTON, wrong);
    if zero_tap && !code.accepted {
        wrong.push(Refusal::empty(
            "kind.accepted",
            "You have to accept this first.",
        ));
    }
}

fn is_package(name: &str) -> bool {
    let is_part =
        |part: &str| is_word(part) && part.starts_with(|first: char| first.is_ascii_alphabetic());
    name.contains('.') && length(name) <= LONGEST_PACKAGE && name.split('.').all(is_part)
}

fn is_hash(hash: &str) -> bool {
    let fits = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=');
    hash.len() == HASH_LENGTH && hash.bytes().all(fits)
}
