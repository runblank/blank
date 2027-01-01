use blank_whatsapp::{ButtonKind, Category, Header, SentTemplate};
use gpui::{AnyElement, App};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button},
    cards::button_icon,
    permission::{permission, permission_sheet},
    said::top,
    sheet::Sheet,
};
use crate::icons;

/// How many buttons stand under a message before the rest moves into a sheet.
const MOST_BUTTONS: usize = 3;

/// A template as it arrives.
pub(super) fn template(sent: &SentTemplate, brush: &Brush, cx: &mut App) -> Vec<AnyElement> {
    let zoom = brush.zoom;
    let bubble = Bubble::new(zoom);
    let bubble = if sent.header == Header::None {
        bubble
    } else {
        bubble.wide()
    };
    let bubble = top(bubble, &sent.header, brush)
        .text(&Formatted::new(&sent.body))
        .footer(&sent.footer);
    if asks_to_call(sent) {
        return vec![bubble.draw(), permission(brush, cx)];
    }
    let more = sent.buttons.len() > MOST_BUTTONS;
    let shown = if more { MOST_BUTTONS - 1 } else { MOST_BUTTONS };
    let bubble = sent.buttons.iter().take(shown).fold(bubble, |bubble, one| {
        // A code that fills itself in has nothing to copy.
        let fills_itself = sent.category == Category::Authentication && one.value.is_empty();
        let icon = (!fills_itself).then(|| button_icon(one.kind));
        bubble.button(button(icon, &one.text, zoom))
    });
    let bubble = if more {
        let all = button(Some(icons::LIST), "See all options", zoom);
        bubble.button(brush.opens(0, all))
    } else {
        bubble
    };
    vec![bubble.draw()]
}

fn asks_to_call(sent: &SentTemplate) -> bool {
    let mut buttons = sent.buttons.iter();
    buttons.any(|button| button.kind == ButtonKind::CallPermission)
}

/// The sheet that opens from a button of a template.
pub(super) fn template_sheet(sent: &SentTemplate, brush: &Brush) -> Option<AnyElement> {
    Some(match &sent.special {
        None if asks_to_call(sent) => permission_sheet(brush),
        None => sent
            .buttons
            .iter()
            .fold(
                Sheet::new("All options", brush).only_shows(),
                |sheet, one| {
                    let words = if one.text.is_empty() {
                        "Button"
                    } else {
                        &one.text
                    };
                    sheet.line(Some(button_icon(one.kind)), words)
                },
            )
            .draw(),
        _ => return None,
    })
}
