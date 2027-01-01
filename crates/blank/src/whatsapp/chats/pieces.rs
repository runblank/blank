//! The pieces a message is put together from: a picture, a file, a contact, the message it
//! answers, the buttons under it.

use blank_theme::ActiveTheme;
use gpui::{App, Div, FontWeight, SharedString, div, prelude::*, px};

/// The message this one answers: who wrote it and its words, each on one line.
pub fn quote(who: SharedString, words: SharedString, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .max_w(px(420.0))
        .mt(px(1.0))
        .mb(px(6.0))
        .pt(px(4.0))
        .pb(px(5.0))
        .px(px(9.0))
        .border_l(px(3.0))
        .border_color(colors.main)
        .rounded(px(4.0))
        .bg(colors.bg)
        .child(
            div()
                .truncate()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(who),
        )
        .child(
            div()
                .truncate()
                .line_height(px(17.0))
                .text_color(colors.soft)
                .child(words),
        )
}
