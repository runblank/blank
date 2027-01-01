//! How many mistakes are left, beside the button that goes on.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{AnyElement, App, ClickEvent, FontWeight, Window, div, prelude::*, px};

/// "2 to fix", which leads to the first one. Nothing while everything is right.
pub fn to_fix(
    count: usize,
    go: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<AnyElement> {
    let link = || {
        div()
            .id("to-fix")
            .mr(px(10.0))
            .text_body()
            .font_weight(FontWeight::MEDIUM)
            .text_color(cx.theme().colors.bad)
            .cursor_pointer()
            .hover(|link| link.underline())
            .on_click(go)
            .child(format!("{count} to fix"))
            .into_any_element()
    };
    (count > 0).then(link)
}
