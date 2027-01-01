//! The buttons under a template.

use crate::{
    ButtonKind, Category, Fix, Refusal, Template, TemplateButton,
    refusals::business::flow_stopped,
    rules::{
        address::{NEEDS_SCHEME, lacks_only_scheme, wrong_button_address, wrong_phone},
        emoji::has_emoji,
        text::{has_formatting, length, too_long},
    },
};

use super::{Known, LONGEST_BUTTON, LONGEST_CODE, MOST_BUTTONS};
use crate::rules::address::LONGEST_ADDRESS;

const SAME_TEXT: &str = "Two buttons can't have the same text.";

impl ButtonKind {
    /// Every kind, in the order the form offers them: first the replies, then the rest.
    pub const ALL: [ButtonKind; 9] = [
        ButtonKind::StopPromotions,
        ButtonKind::Reply,
        ButtonKind::Website,
        ButtonKind::WhatsAppCall,
        ButtonKind::PhoneNumber,
        ButtonKind::Flow,
        ButtonKind::CallPermission,
        ButtonKind::CopyCode,
        ButtonKind::ShareContact,
    ];

    /// Meta's own words, for a button whose text can't be changed.
    pub fn own_text(self) -> Option<&'static str> {
        match self {
            ButtonKind::StopPromotions => Some("Stop promotions"),
            ButtonKind::CallPermission => Some("Choose preference"),
            ButtonKind::CopyCode => Some("Copy offer code"),
            ButtonKind::ShareContact => Some("Share Contact Info"),
            _ => None,
        }
    }

    /// Whether tapping it answers in the chat.
    pub fn is_reply(self) -> bool {
        matches!(self, ButtonKind::Reply | ButtonKind::StopPromotions)
    }

    /// How many of it one template can have, when that is fewer than all.
    pub fn most(self) -> Option<usize> {
        match self {
            ButtonKind::Reply => None,
            ButtonKind::Website => Some(2),
            _ => Some(1),
        }
    }

    /// The only categories that can have it.
    pub fn only_in(self) -> Option<&'static [Category]> {
        match self {
            ButtonKind::StopPromotions | ButtonKind::WhatsAppCall => Some(&[Category::Marketing]),
            ButtonKind::CallPermission | ButtonKind::ShareContact => {
                Some(&[Category::Marketing, Category::Utility])
            }
            _ => None,
        }
    }

    /// Whether no other button can stand next to it.
    pub fn stands_alone(self) -> bool {
        self == ButtonKind::CallPermission
    }
}

impl Category {
    /// The category as Meta writes it.
    pub fn name(self) -> &'static str {
        match self {
            Category::Marketing => "Marketing",
            Category::Utility => "Utility",
            Category::Authentication => "Authentication",
        }
    }
}

/// The most characters on a button of this kind.
pub fn most_button_text(kind: ButtonKind) -> usize {
    match kind {
        ButtonKind::WhatsAppCall => 20,
        ButtonKind::Flow => 25,
        _ => LONGEST_BUTTON,
    }
}

/// Checks the words on a button.
pub(super) fn check_text(at: &str, text: &str, most: usize, wrong: &mut Vec<Refusal>) {
    if text.trim().is_empty() {
        wrong.push(Refusal::empty(at, "Enter the button text."));
        return;
    }
    wrong.extend(too_long(at, text, most));
    if text.contains("{{") || text.contains("}}") {
        wrong.push(Refusal::at(at, "Button text can't have variables."));
    } else if has_emoji(text) {
        wrong.push(Refusal::at(at, "Button text can't have emojis."));
    } else if has_formatting(text) {
        wrong.push(Refusal::at(at, "Button text can't have formatting."));
    }
}

pub(super) fn check(template: &Template, known: &Known, wrong: &mut Vec<Refusal>) {
    let buttons = &template.buttons;
    if buttons.len() > MOST_BUTTONS {
        wrong.push(Refusal::at(
            "buttons",
            format!("A template can have {MOST_BUTTONS} buttons."),
        ));
    }
    for (place, button) in buttons.iter().enumerate() {
        let (kind, before) = (button.kind, &buttons[..place]);
        let at = |field: &str| format!("buttons.{place}.{field}");
        if let Some(only) = kind
            .only_in()
            .filter(|only| !only.contains(&template.category))
        {
            let names: Vec<&str> = only.iter().map(|category| category.name()).collect();
            wrong.push(Refusal::at(
                at("kind"),
                format!(
                    "Only {} templates can have this button.",
                    names.join(" and ")
                ),
            ));
        }
        if let Some(most) = kind.most()
            && before.iter().filter(|other| other.kind == kind).count() >= most
        {
            wrong.push(Refusal::at(
                at("kind"),
                format!("Up to {most} of this button."),
            ));
        }
        if kind.stands_alone() && buttons.len() > 1 {
            wrong.push(Refusal::at(
                at("kind"),
                "Other buttons can't go next to this one.",
            ));
        }
        if kind.own_text().is_none() {
            check_text(&at("text"), &button.text, most_button_text(kind), wrong);
        }
        let text = shown_text(button);
        if !text.is_empty() && before.iter().any(|other| shown_text(other) == text) {
            wrong.push(Refusal::at(at("text"), SAME_TEXT));
        }
        // The form of a ready template is Meta's own.
        if kind != ButtonKind::Flow || template.ready.is_none() {
            check_value(button, known, &at, wrong);
        }
    }
}

/// The words on the button, so that two of them can be held against each other.
fn shown_text(button: &TemplateButton) -> String {
    button
        .kind
        .own_text()
        .unwrap_or(&button.text)
        .trim()
        .to_lowercase()
}

/// Checks what stands behind a button.
fn check_value(
    button: &TemplateButton,
    known: &Known,
    at: &dyn Fn(&str) -> String,
    wrong: &mut Vec<Refusal>,
) {
    let value = button.value.trim();
    match button.kind {
        ButtonKind::Website => check_address(button, at, wrong),
        ButtonKind::PhoneNumber => {
            let country = known.country_of(value, &button.country);
            wrong.extend(wrong_phone(value, country).map(|why| match value {
                "" => Refusal::empty(at("value"), why),
                _ => Refusal::at(at("value"), why),
            }));
        }
        ButtonKind::Flow if value.is_empty() => {
            wrong.push(Refusal::empty(at("value"), "Choose a flow."));
        }
        ButtonKind::Flow if known.stopped_flows.iter().any(|flow| flow == value) => {
            wrong.push(Refusal::at(at("value"), flow_stopped(value).why));
        }
        ButtonKind::Flow => {
            if known
                .flows
                .is_some_and(|flows| !flows.iter().any(|flow| flow == value))
            {
                wrong.push(Refusal::at(
                    at("value"),
                    format!("{value} isn't published."),
                ));
            }
        }
        ButtonKind::CopyCode if value.is_empty() => {
            wrong.push(Refusal::empty(at("value"), "Enter a sample code."));
        }
        ButtonKind::CopyCode => wrong.extend(too_long(&at("value"), value, LONGEST_CODE)),
        _ => {}
    }
}

fn check_address(button: &TemplateButton, at: &dyn Fn(&str) -> String, wrong: &mut Vec<Refusal>) {
    let (address, field) = (button.value.trim(), at("value"));
    if address.contains("{{") || address.contains("}}") {
        wrong.push(Refusal::at(
            field,
            match button.dynamic {
                true => "Leave the variable out. It's added at the end for you.",
                false => "A variable can only be at the end. Set URL type to Dynamic.",
            },
        ));
    } else if let Some(why) = wrong_button_address(address) {
        let refusal = match address {
            "" => Refusal::empty(field, why),
            _ => Refusal::at(field, why),
        };
        wrong.push(match why == NEEDS_SCHEME && lacks_only_scheme(address) {
            true => refusal.fix(Fix::AddHttps),
            false => refusal,
        });
    } else if length(address) > LONGEST_ADDRESS {
        wrong.extend(too_long(&field, address, LONGEST_ADDRESS));
    } else if button.dynamic {
        check_sample(&at("sample"), address, &button.sample, wrong);
    }
}

/// Checks the sample of an address that ends differently for each person.
pub(super) fn check_sample(at: &str, address: &str, sample: &str, wrong: &mut Vec<Refusal>) {
    let sample = sample.trim();
    if sample.is_empty() {
        wrong.push(Refusal::empty(at, "Enter a sample address."));
    } else if sample == address
        || !sample.starts_with(address)
        || sample.contains(char::is_whitespace)
    {
        wrong.push(Refusal::at(
            at,
            format!("Start the sample with {address} and add the part that changes."),
        ));
    }
}

/// Some buttons can only be seen on a phone.
pub(super) fn check_computer(template: &Template, wrong: &mut Vec<Refusal>) {
    let buttons = &template.buttons;
    let replies = buttons
        .iter()
        .filter(|button| button.kind.is_reply())
        .count();
    if buttons.len() > 3 || (replies > 0 && replies < buttons.len()) {
        wrong.push(
            Refusal::at(
                "buttons",
                "WhatsApp on a computer can't show this message. People will have to open it on \
                 their phone.",
            )
            .warning(),
        );
    }
}
