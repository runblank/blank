//! One template in the list of a chooser.

use blank_protocol::whatsapp::TemplateLine;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Div, FontWeight, div, prelude::*, px};

use crate::whatsapp::parts::found;

/// The language that goes without saying.
const USUAL: &str = "English";

/// The name of a template with its category, and its message in one line under them.
pub(super) fn template_row(line: &TemplateLine, search: &str, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let mut kind = line.category.name().to_string();
    if line.language != USUAL {
        kind = format!("{kind}, {}", line.language);
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(1.0))
        .py(px(8.0))
        .pl(px(20.0))
        .pr(px(14.0))
        .border_b_1()
        .border_color(colors.line)
        .text_body()
        .line_height(px(20.0))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight(550.0))
                        .child(found(line.name.clone(), search, cx)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_meta()
                        .line_height(px(20.0))
                        .text_color(colors.soft)
                        .child(kind),
                ),
        )
        .child(div().truncate().text_color(colors.soft).child(found(
            in_one_line(&line.text),
            search,
            cx,
        )))
}

/// A message without its line breaks and the signs for bold words.
fn in_one_line(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ").replace('*', "")
}
