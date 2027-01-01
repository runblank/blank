//! The box at the bottom when nothing can be written: why, and the one button that helps, when
//! there is one.

use blank_theme::ActiveTheme;
use blank_ui::{Button, sizes::CORNER_CONTAINER};
use gpui::{App, Div, SharedString, div, prelude::*, px};

use crate::whatsapp::parts::{Notice, NoticeSign};

/// Why nothing can be written here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    pub words: SharedString,
    pub sign: NoticeSign,
    /// The words of the button. Missing where nothing helps any more.
    pub button: Option<SharedString>,
}

/// The box with the reason and `button` under it.
pub fn lock_box(lock: &Lock, button: Option<Button>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .mt(px(4.0))
        .mx(px(14.0))
        .mb(px(12.0))
        .border_1()
        .border_color(colors.edge)
        .rounded(px(CORNER_CONTAINER))
        .bg(colors.field)
        .child(
            div()
                .mt(px(8.0))
                .mx(px(8.0))
                .mb(px(10.0))
                .child(Notice::new(lock.words.clone()).sign(lock.sign)),
        )
        .children(button.map(|button| {
            div()
                .flex()
                .justify_end()
                .h(px(38.0))
                .px(px(8.0))
                .child(button)
        }))
}
