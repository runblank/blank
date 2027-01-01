//! The kinds of button a template can have: what the form calls them, and which of them can
//! be chosen beside the others.

use blank_whatsapp::{ButtonKind, Category, Template, TemplateButton};

use crate::whatsapp::parts::{MenuChoice, MenuLine};

/// A kind of button as the form calls it.
pub fn button_name(kind: ButtonKind) -> &'static str {
    match kind {
        ButtonKind::Reply => "Custom",
        ButtonKind::StopPromotions => "Marketing opt-out",
        ButtonKind::Website => "Visit website",
        ButtonKind::WhatsAppCall => "Call on WhatsApp",
        ButtonKind::PhoneNumber => "Call phone number",
        ButtonKind::Flow => "Complete flow",
        ButtonKind::CallPermission => "Calling permissions request",
        ButtonKind::CopyCode => "Copy offer code",
        ButtonKind::ShareContact => "Share contact info",
    }
}

/// The kind with this name.
pub fn button_called(name: &str) -> Option<ButtonKind> {
    ButtonKind::ALL
        .into_iter()
        .find(|kind| button_name(*kind) == name)
}

/// The choices for the button at `place`, or for a new one. A kind that can't stand there says
/// why, in quiet words.
pub fn kind_choices(template: &Template, place: Option<usize>, replies: bool) -> Vec<MenuLine> {
    let others = template.buttons.iter().enumerate();
    let others: Vec<&TemplateButton> = others
        .filter(|(at, _)| Some(*at) != place)
        .map(|(_, button)| button)
        .collect();
    let now = place.and_then(|place| template.buttons.get(place));
    let kinds = ButtonKind::ALL.into_iter();
    kinds
        .filter(|kind| kind.is_reply() == replies)
        .map(|kind| {
            let name = button_name(kind);
            let (limit, free) = limit(kind, template.category, &others);
            let chosen = now.is_some_and(|button| button.kind == kind);
            let choice = MenuChoice::new(name, name).chosen(chosen).disabled(!free);
            let choice = match limit {
                Some(limit) => choice.more(limit),
                None => choice,
            };
            choice.into()
        })
        .collect()
}

/// What limits a kind of button, and whether one more can stand beside `others`.
fn limit(
    kind: ButtonKind,
    category: Category,
    others: &[&TemplateButton],
) -> (Option<String>, bool) {
    if let Some(only) = kind.only_in().filter(|only| !only.contains(&category)) {
        let names: Vec<&str> = only.iter().map(|category| category.name()).collect();
        return (Some(format!("{} only", names.join(" and "))), false);
    }
    if kind.stands_alone() {
        return (Some("No other buttons".to_string()), others.is_empty());
    }
    let same = others.iter().filter(|other| other.kind == kind).count();
    let free = kind.most().is_none_or(|most| same < most);
    let words = kind.most().map(|most| match most {
        1 => "1 button maximum".to_string(),
        most => format!("{most} buttons maximum"),
    });
    (
        words,
        free && !others.iter().any(|other| other.kind.stands_alone()),
    )
}
