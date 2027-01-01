//! How much of something it is, as a line that is partly filled.

use blank_theme::ActiveTheme;
use gpui::{App, Div, div, prelude::*, px, relative};

/// A line filled up to `share`, which goes from 0 to 1. It takes the room that is left.
pub fn share_bar(share: f32, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let filled = div()
        .h_full()
        .w(relative(share.clamp(0.0, 1.0)))
        .rounded(px(4.0))
        .bg(colors.main);
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(8.0))
        .rounded(px(4.0))
        .bg(colors.fill)
        .child(filled)
}
