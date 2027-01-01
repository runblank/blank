//! The choice where a number is used: on the phone too, or only in Blank.

use blank_theme::ActiveTheme;
use gpui::{App, Div, Stateful, prelude::*};

use crate::whatsapp::parts::choice_card;

/// One of the two choices, with the circle that says whether it is taken.
pub(super) fn where_used(on_phone: bool, chosen: bool, cx: &App) -> Stateful<Div> {
    let (id, name, calls) = if on_phone {
        (
            "connect-on-phone",
            "On my phone and in Blank",
            "Calls ring on the phone.",
        )
    } else {
        (
            "connect-only-here",
            "Only in Blank",
            "Calls ring in Blank once Meta has verified your business.",
        )
    };
    let over = cx.theme().colors.edge_over;
    choice_card(id, name, Some(calls), chosen, cx)
        .cursor_pointer()
        .when(!chosen, |this| {
            this.hover(move |style| style.border_color(over))
        })
}
