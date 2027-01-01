//! A field that opens something of its own when it is clicked, such as a menu or a window. It
//! looks like the fields with a list of choices.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use gpui::{App, ElementId, SharedString, Stateful, div, prelude::*, px, svg};

use crate::whatsapp::parts::{FieldLook, form_frame};

/// The field, saying `words`. `up` is whether what it opens is open.
pub fn choice_box(
    id: impl Into<ElementId>,
    words: impl Into<SharedString>,
    bad: bool,
    up: bool,
    cx: &App,
) -> Stateful<gpui::Div> {
    let look = FieldLook {
        bad,
        disabled: false,
    };
    form_frame(look, up, cx)
        .id(id)
        .h(px(30.0))
        .gap(px(5.0))
        .px(px(9.0))
        .cursor_pointer()
        .child(div().flex_1().min_w_0().truncate().child(words.into()))
        .child(
            svg()
                .data(icons::CHEVRON_DOWN)
                .flex_none()
                .size(px(13.0))
                .text_color(cx.theme().colors.soft),
        )
}
