//! Lines to click in what floats under a button, and the tick box in them.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_SMALL};
use gpui::{App, Div, ElementId, Stateful, div, prelude::*, px, svg};

/// One line to click. It is marked while `lit`, for the one the keys are on.
pub fn popup_line(id: impl Into<ElementId>, lit: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.0))
        .h(px(27.0))
        .px(px(9.0))
        .rounded(px(CORNER_SMALL))
        .whitespace_nowrap()
        .cursor_pointer()
        .when(lit, |this| this.bg(colors.hover))
        .hover(move |style| style.bg(colors.hover))
}

/// A tick box that is only drawn, for a line that is clicked as a whole.
pub fn tick_mark(ticked: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let (line, fill) = match ticked {
        true => (colors.main, colors.main),
        false => (colors.mark, colors.field),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(15.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(line)
        .bg(fill)
        .when(ticked, |this| {
            let check = svg().data(icons::CHECK).flex_none().size(px(15.0));
            this.child(check.text_color(colors.on_main))
        })
}
