use gpui::{AnyElement, FontWeight, div, prelude::*};

use super::{
    brush::Brush,
    bubble::{Bubble, button_row, button_words},
    colors,
    phone::icon,
    sheet::{Sheet, line, ring},
};
use crate::icons;

/// What a person can answer, in WhatsApp's words.
const ANSWERS: [&str; 3] = ["Allow calls", "Temporarily allow calls", "Not at this time"];

fn question(brush: &Brush) -> String {
    format!("Can {} call you?", brush.business)
}

/// WhatsApp's own card that asks whether the business may call.
pub(super) fn permission(brush: &Brush, cx: &gpui::App) -> AnyElement {
    let zoom = brush.zoom;
    let chosen = brush.touched.read(cx).chosen(brush.message);
    let answer = chosen
        .and_then(|row| ANSWERS.get(row).copied())
        .unwrap_or("Choose preference");
    let card = div()
        .flex()
        .items_start()
        .gap(zoom.px(10.0))
        .pt(zoom.px(10.0))
        .px(zoom.px(10.0))
        .pb(zoom.px(9.0))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(zoom.px(32.0))
                .rounded_full()
                .bg(colors::call_fill())
                .child(icon(icons::PHONE, 15.0, colors::call_icon(), zoom)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .line_height(zoom.px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(question(brush)),
                )
                .child(
                    div()
                        .mt(zoom.px(2.0))
                        .text_size(zoom.px(12.0))
                        .line_height(zoom.px(16.0))
                        .text_color(colors::soft())
                        .child("You can update your preference anytime in the business profile."),
                ),
        );
    let choose = button_row(zoom)
        .child(button_words(answer).text_color(colors::answer()))
        .child(icon(icons::CHEVRON_DOWN, 15.0, colors::button(), zoom));
    Bubble::new(zoom)
        .timeless()
        .part(card)
        .button(brush.opens(0, choose))
        .draw()
}

/// The three answers WhatsApp offers. Tapping one chooses it.
pub(super) fn permission_sheet(brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    ANSWERS
        .iter()
        .enumerate()
        .fold(Sheet::new(question(brush), brush), |sheet, (row, words)| {
            let touched = brush.touched.clone();
            sheet.part(
                brush.taps(*words, line(Some(ring(zoom)), words, zoom), move |_, cx| {
                    touched.update(cx, |touched, cx| touched.choose(row, cx));
                }),
            )
        })
        .draw()
}
