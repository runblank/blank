//! How a template compares with those of similar businesses.

use blank_protocol::whatsapp::Compared;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Div, FontWeight, SharedString, div, prelude::*, px, relative};

use super::estimates::country_name;
use crate::whatsapp::parts::when::written_day;

/// How wide the words, the own share and that of the others are beside the bar.
const WORDS: f32 = 78.0;
const YOU: f32 = 44.0;
const OTHERS: f32 = 74.0;

/// The shares of the last 30 days as bars, with a mark where the best of the `others` stand.
/// `figures` are how many messages arrived, how many were read, and how many had taps.
pub fn compared(
    [delivered, read, tapped]: [u64; 3],
    taps: SharedString,
    others: Option<&Compared>,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let share = |part: u64| part as f64 * 100.0 / delivered.max(1) as f64;
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .h(px(24.0))
        .child(div().flex_1().text_button().child("Last 30 days"))
        .child(cell(YOU, cx).child("You"))
        .children(others.map(|_| cell(OTHERS, cx).child("Top 25%")));
    let read = bar(
        "Read".into(),
        share(read).round(),
        others.map(|all| all.read),
        cx,
    );
    let taps = bar(taps, share(tapped), others.map(|all| all.tapped), cx);
    let about = others.map(|others| {
        let country = country_name(&others.country);
        // The month and the day stay on one line.
        let day = written_day(&others.day).replacen(' ', "\u{a0}", 1);
        let words = format!("Compared with similar businesses in {country} on {day}.");
        let about = div().mt(px(7.5)).line_height(px(20.5));
        about.text_color(colors.soft).child(words)
    });
    div().child(head).child(read).child(taps).children(about)
}

/// A small quiet word at the right of its room.
fn cell(width: f32, cx: &App) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .text_right()
        .text_meta()
        .text_color(cx.theme().colors.soft)
}

fn bar(words: SharedString, own: f64, others: Option<f64>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let part = |share: f64| relative((share / 100.0).clamp(0.0, 1.0) as f32);
    let mark = others.map(|others| {
        div()
            .absolute()
            .top(px(-4.0))
            .left(part(others))
            .w(px(2.0))
            .h(px(16.0))
            .rounded(px(1.0))
            .bg(colors.ink)
    });
    let line = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(8.0))
        .rounded(px(4.0))
        .bg(colors.fill)
        .child(div().h_full().w(part(own)).rounded(px(4.0)).bg(colors.main))
        .children(mark);
    let decimals = if own < 10.0 { 1 } else { 0 };
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .h(px(28.0))
        .child(div().flex_none().w(px(WORDS)).child(words))
        .child(line)
        .child(
            div()
                .flex_none()
                .w(px(YOU))
                .text_right()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{own:.decimals$}%")),
        )
        .children(others.map(|others| {
            let share = div().flex_none().w(px(OTHERS)).text_right();
            share.text_color(colors.soft).child(format!("{others}%"))
        }))
}
