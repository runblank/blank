use gpui::{BoxShadow, Div, FontWeight, SharedString, div, prelude::*, px};

use super::{Zoom, colors, phone::icon};
use crate::icons;

/// The box for writing and the round button that records. `typed` stands in the box.
pub(super) fn writing_box(typed: &str, zoom: Zoom) -> Div {
    let words = if typed.is_empty() {
        div().child("Message")
    } else {
        div()
            .min_w_0()
            .max_h(zoom.px(85.0))
            .overflow_hidden()
            .line_height(zoom.px(17.0))
            .text_color(colors::ink())
            .child(typed.to_owned())
    };
    div()
        .absolute()
        .left(zoom.px(7.0))
        .right(zoom.px(7.0))
        .bottom(zoom.px(12.0))
        .flex()
        .items_end()
        .gap(zoom.px(6.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .gap(zoom.px(8.0))
                .map(|field| {
                    if typed.is_empty() {
                        field.items_center().h(zoom.px(36.0))
                    } else {
                        field.items_end().min_h(zoom.px(38.0)).py(zoom.px(9.0))
                    }
                })
                .px(zoom.px(11.0))
                .rounded(zoom.px(18.0))
                .bg(colors::paper())
                .text_size(zoom.px(13.5))
                .text_color(colors::hint())
                .child(icon(icons::SMILE, 17.0, colors::icon(), zoom))
                .child(words.flex_1())
                .child(icon(icons::PAPERCLIP, 17.0, colors::icon(), zoom))
                .child(icon(icons::CAMERA, 17.0, colors::icon(), zoom)),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(zoom.px(36.0))
                .rounded_full()
                .bg(colors::green())
                .child(icon(icons::MIC, 17.0, colors::paper(), zoom)),
        )
}

/// Questions a person can tap instead of writing, at the lower end of the chat.
pub(super) fn questions(questions: &[SharedString], zoom: Zoom) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(zoom.px(6.0))
        .w_full()
        .mt_auto()
        .pt(zoom.px(2.0))
        .children(questions.iter().map(|question| {
            div()
                .py(zoom.px(9.0))
                .px(zoom.px(12.0))
                .rounded(zoom.px(9.0))
                .bg(colors::paper())
                .shadow(vec![
                    BoxShadow::new(px(0.0), zoom.px(1.0), colors::shade())
                        .blur_radius(zoom.px(1.0)),
                ])
                .line_height(zoom.px(17.0))
                .text_center()
                .text_color(colors::link())
                .font_weight(FontWeight::MEDIUM)
                .child(question.clone())
        }))
}

/// The commands a person sees who typed a slash, each with what it does.
pub(super) fn commands(commands: &[(SharedString, SharedString)], zoom: Zoom) -> Div {
    div()
        .flex_none()
        .mt_auto()
        .mx(zoom.px(-10.0))
        .mb(zoom.px(-8.0))
        .w(zoom.px(254.0))
        .rounded_t(zoom.px(10.0))
        .bg(colors::paper())
        .children(commands.iter().map(|(name, note)| {
            div()
                .py(zoom.px(8.0))
                .px(zoom.px(14.0))
                .border_b(zoom.px(1.0))
                .border_color(colors::row_line())
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("/{name}")),
                )
                .child(
                    div()
                        .text_size(zoom.px(12.0))
                        .line_height(zoom.px(15.0))
                        .text_color(colors::soft())
                        .child(note.clone()),
                )
        }))
}
