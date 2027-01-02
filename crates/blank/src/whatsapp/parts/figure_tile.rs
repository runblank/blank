//! A figure in a box of its own, such as how many messages were sent.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTROL};
use gpui::{App, Div, FontWeight, Stateful, div, prelude::*, px};

/// A figure under what it is, with a few small words below it. The one that a chart shows has
/// a thicker line around it. Say what a click does with `on_click`.
pub fn figure_tile(
    words: &'static str,
    value: String,
    under: Option<String>,
    is_shown: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let small = || {
        div()
            .h(px(16.0))
            .text_meta()
            .line_height(px(16.0))
            .text_color(colors.soft)
            .truncate()
    };
    // The thicker line lies inside of the box.
    let inner = div()
        .absolute()
        .inset_0()
        .rounded(px(CORNER_CONTROL - 1.0))
        .border_1()
        .border_color(colors.main);
    div()
        .id(words)
        .relative()
        .min_w_0()
        .pt(px(9.0))
        .px(px(12.0))
        .pb(px(8.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(if is_shown { colors.main } else { colors.edge })
        .bg(colors.field)
        .cursor_pointer()
        .when(!is_shown, |tile| {
            tile.hover(|style| style.border_color(colors.mark))
        })
        .when(is_shown, |tile| tile.child(inner))
        .child(small().child(words))
        .child(
            div()
                .text_size(px(17.0))
                .line_height(px(24.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(value),
        )
        .child(small().children(under))
}
