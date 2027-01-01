//! What floats at a message: how far it came, and the reactions to choose from.

use blank_theme::ActiveTheme;
use gpui::{App, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};

use super::message::{Reached, Way};
use crate::whatsapp::parts::{When, popup_frame};

/// The reactions to choose from.
pub const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// When a message of ours was sent, delivered, read and, for a voice message, played.
pub fn way_popup(way: &Way, voice: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let line = |label: &'static str, at: Option<i64>| {
        let when = at.map_or("Not yet".to_string(), |at| {
            When::at(at).full_date_and_time()
        });
        div()
            .flex()
            .justify_between()
            .gap(px(26.0))
            .child(div().text_color(colors.soft).child(label))
            .child(div().font_weight(FontWeight::MEDIUM).child(when))
    };
    popup_frame(cx)
        .px(px(12.0))
        .py(px(8.0))
        .line_height(px(24.0))
        .whitespace_nowrap()
        .child(line("Sent", way.sent))
        .child(line("Delivered", way.delivered))
        .child(line("Read", way.read))
        .when(voice, |this| this.child(line("Played", way.played)))
        .when(way.delivered.is_none() && way.read.is_none(), |this| {
            this.child(
                div()
                    .mt(px(5.0))
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(colors.line)
                    .text_color(colors.soft)
                    .child("WhatsApp keeps trying for 30 days."),
            )
        })
}

/// Who of a group read a message of ours and who only has it.
pub fn reached_popup(reached: &Reached, cx: &App) -> Div {
    let line = |label: &'static str, people: &SharedString| {
        div()
            .flex()
            .justify_between()
            .gap(px(26.0))
            .child(
                div()
                    .flex_none()
                    .text_color(cx.theme().colors.soft)
                    .child(label),
            )
            .child(
                div()
                    .max_w(px(250.0))
                    .text_right()
                    .font_weight(FontWeight::MEDIUM)
                    .child(people.clone()),
            )
    };
    popup_frame(cx)
        .px(px(12.0))
        .py(px(8.0))
        .line_height(px(24.0))
        .child(line("Read", &reached.read))
        .child(line("Delivered", &reached.delivered))
}

/// One reaction to choose, filled when it is the one that stands.
pub fn reaction_button(index: usize, emoji: &'static str, chosen: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(SharedString::from(format!("reaction-{index}")))
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.0))
        .rounded(px(5.0))
        .text_size(px(17.0))
        .when(chosen, |this| this.bg(colors.pick))
        .when(!chosen, |this| this.hover(|style| style.bg(colors.hover)))
        .cursor_pointer()
        .child(emoji)
}
