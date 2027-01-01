use gpui::{Div, FontWeight, SharedString, div, prelude::*};

use super::{Zoom, colors};

/// The name of a place and its address under it.
pub(super) fn place_words(
    name: impl Into<SharedString>,
    address: impl Into<SharedString>,
    zoom: Zoom,
) -> Div {
    div()
        .pt(zoom.px(7.0))
        .px(zoom.px(9.0))
        .line_height(zoom.px(17.0))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(name.into()))
        .child(
            div()
                .text_size(zoom.px(12.0))
                .text_color(colors::soft())
                .child(address.into()),
        )
}
