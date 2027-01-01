//! How the pages that connect a number look: a card with what there is to do, and beside it
//! the steps in the order they come.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTAINER};
use gpui::{App, Div, SharedString, Stateful, div, prelude::*, px};

use crate::whatsapp::{logo, parts::Notice};

/// How wide the card is, and how wide the steps beside it get.
const CARD_WIDTH: f32 = 392.0;
const STEPS_WIDTH: f32 = 480.0;

/// The height of a line of text on these pages.
const LINE: f32 = 20.0;

/// A page with its card and the steps beside it. It scrolls when the window is small.
pub(super) fn steps_page(id: &'static str, card: Div, steps: Div) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_1()
        .min_h_0()
        .items_start()
        .gap(px(32.0))
        .pt(px(20.0))
        .px(px(26.0))
        .pb(px(24.0))
        .overflow_y_scroll()
        .text_body()
        .line_height(px(LINE))
        .child(card)
        .child(steps)
}

/// The card, with the logo and a name at its top.
pub(super) fn steps_card(name: impl Into<SharedString>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(CARD_WIDTH))
        .pt(px(16.0))
        .px(px(18.0))
        .pb(px(18.0))
        .rounded(px(CORNER_CONTAINER))
        .border_1()
        .border_color(colors.line)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .min_h(px(28.0))
                .text_button()
                .line_height(px(LINE))
                .text_color(colors.ink)
                .child(logo(px(28.0)))
                .child(name.into()),
        )
}

/// The steps with their numbers, and under them what has to be known before.
pub(super) fn steps_list(steps: &[&'static str], notice: Option<&'static str>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let lines = steps.iter().enumerate().map(|(at, step)| {
        div()
            .flex()
            .items_start()
            .child(
                div()
                    .flex_none()
                    .w(px(20.0))
                    .text_color(colors.hint)
                    .child(SharedString::from((at + 1).to_string())),
            )
            .child(div().flex_1().min_w_0().child(*step))
    });
    steps_column(cx)
        .children(lines)
        .children(notice.map(|words| div().mt(px(7.0)).child(Notice::new(words).narrow())))
}

/// What stands beside the card, one thing under the other.
fn steps_column(cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .max_w(px(STEPS_WIDTH))
        .pt(px(17.0))
        .gap(px(9.0))
        .text_color(cx.theme().colors.soft)
}

/// Words beside the card that are no steps, one line each.
pub(super) fn steps_words(words: &[&'static str], cx: &App) -> Div {
    steps_column(cx).children(words.iter().map(|words| div().child(*words)))
}

/// Why something did not work, in red under the button that began it.
pub(super) fn steps_failure(why: SharedString, cx: &App) -> Div {
    div()
        .mt(px(8.0))
        .text_color(cx.theme().colors.bad)
        .child(why)
}
