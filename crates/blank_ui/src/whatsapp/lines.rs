use blank_theme::ActiveTheme;
use gpui::{App, Div, FontWeight, SharedString, div, prelude::*, px, svg};

use crate::icons;

/// A file in one of Blank's own chats: its icon, its name and a small line, such as its size.
/// `mine` is for a message from the business, which stands on another ground.
pub fn file_line(
    name: impl Into<SharedString>,
    small: impl Into<SharedString>,
    mine: bool,
    cx: &App,
) -> Div {
    let picture = svg()
        .data(icons::FILE_TEXT)
        .size(px(18.0))
        .text_color(cx.theme().colors.soft);
    with_lines(
        square(mine, cx).rounded(px(5.0)).child(picture),
        name,
        small,
        cx,
    )
}

/// A contact in one of Blank's own chats: the letters of a person, the name and the number.
pub fn contact_line(
    letters: impl Into<SharedString>,
    name: impl Into<SharedString>,
    small: impl Into<SharedString>,
    mine: bool,
    cx: &App,
) -> Div {
    let picture = square(mine, cx)
        .rounded_full()
        .text_color(cx.theme().colors.soft)
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(letters.into());
    with_lines(picture, name, small, cx)
}

fn square(mine: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .bg(if mine { colors.bg } else { colors.fill })
}

fn with_lines(
    picture: Div,
    name: impl Into<SharedString>,
    small: impl Into<SharedString>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_w(px(214.0))
        .pt(px(3.0))
        .pb(px(2.0))
        .child(picture)
        .child(
            div()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(name.into()))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(cx.theme().colors.soft)
                        .child(small.into()),
                ),
        )
}
