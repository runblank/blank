//! The line over a long list: its search field, a row of choices, the filters, and at the
//! right how many there are.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Div, SharedString, div, prelude::*, px};

/// The line over a list under the tabs. Add the search field, the choices and the filters as
/// children, and [`list_count`] last.
pub fn list_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(8.0))
        .pt(px(10.0))
        .pb(px(10.0))
        .pl(px(26.0))
        .pr(px(20.0))
}

/// How many the list has, such as `46 campaigns`. Leave it away while the line with the pages
/// is shown: that one says it too.
pub fn list_count(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex_none()
        .ml_auto()
        .whitespace_nowrap()
        .text_body()
        .line_height(px(28.0))
        .text_color(cx.theme().colors.soft)
        .child(words.into())
}
