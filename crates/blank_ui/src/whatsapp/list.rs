use blank_whatsapp::{ListOption, ListSection};
use gpui::{AnyElement, Div, FontWeight, div, prelude::*};

use super::{Zoom, brush::Brush, colors, sheet::Sheet};

/// The opened list of a message, with its options.
pub(super) fn list_sheet(button: &str, sections: &[ListSection], brush: &Brush) -> AnyElement {
    let sheet = Sheet::new(button.to_owned(), brush);
    sections
        .iter()
        .fold(sheet, |sheet, section| {
            section
                .options
                .iter()
                .fold(sheet, |sheet, row| sheet.part(option(row, brush.zoom)))
        })
        .draw()
}

/// One option by its name.
fn option(option: &ListOption, zoom: Zoom) -> Div {
    let name = if option.name.is_empty() {
        "Option"
    } else {
        &option.name
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(zoom.px(12.0))
        .py(zoom.px(8.0))
        .px(zoom.px(16.0))
        .border_b(zoom.px(1.0))
        .border_color(colors::row_line())
        .text_size(zoom.px(13.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(name.to_owned())),
        )
}
