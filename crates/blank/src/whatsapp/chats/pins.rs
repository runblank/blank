//! The messages that are pinned over a group's chat, and for how long another one can be.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::rules::groups::MOST_PINNED;
use gpui::{App, Div, FontWeight, SharedString, div, prelude::*, px, svg};

use crate::whatsapp::parts::{When, popup_frame};

/// For how many days a message can be pinned.
pub const PIN_FOR: [(u32, &str); 3] = [(1, "24 hours"), (7, "7 days"), (30, "30 days")];

/// How high the line of a pinned message is.
const LINE: f32 = 20.0;
/// The room the words of a pinned message keep beside the day it stays until.
const WORDS_LEAST: f32 = 150.0;

/// One pinned message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub message: SharedString,
    /// Its words on one line.
    pub words: SharedString,
    /// Until when it stays, in seconds since 1970.
    pub until: i64,
}

/// A pinned message in the band under the top of the chat.
pub fn pin_row(pin: &Pin, first: bool, unpin: Button, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.0))
        .h(px(if first { 34.0 } else { 35.0 }))
        .pl(px(22.0))
        .pr(px(12.0))
        .when(!first, |this| this.border_t_1().border_color(colors.line))
        .child(
            svg()
                .data(icons::PIN)
                .flex_none()
                .size(px(13.0))
                .text_color(colors.soft),
        )
        // Where the day has no room beside the words, it wraps onto a second line, which
        // doesn't show.
        .child(
            div()
                .flex()
                .flex_1()
                .flex_wrap()
                .gap_x(px(8.0))
                .min_w_0()
                .h(px(LINE))
                .overflow_hidden()
                .line_height(px(LINE))
                .child(
                    div()
                        .flex_grow(1.0)
                        .flex_basis(px(WORDS_LEAST))
                        .min_w_0()
                        .truncate()
                        .child(pin.words.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.0))
                        .text_color(colors.soft)
                        .child(format!("until {}", When::at(pin.until).full_date())),
                ),
        )
        .child(unpin.quiet().soft().low(24.0))
}

/// Asks for how long a message stays pinned. The choices of [`PIN_FOR`] go below its words.
pub fn pin_popup(pinned: usize, cx: &App) -> Div {
    let full = pinned >= MOST_PINNED;
    let heading = div().pt(px(2.0)).pb(px(4.0)).px(px(6.0));
    popup_frame(cx)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w(px(200.0))
        .pt(px(12.0))
        .px(px(8.0))
        .pb(px(14.0))
        .line_height(px(19.0))
        .child(heading.font_weight(FontWeight::SEMIBOLD).child("Pin for"))
        .children(full.then(|| {
            div()
                .mb(px(9.0))
                .px(px(6.0))
                .child("WhatsApp allows 3 pinned messages. Pinning this one unpins the oldest.")
        }))
}
