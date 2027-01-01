use gpui::{Div, div, prelude::*};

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
