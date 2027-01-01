use blank_whatsapp::{ListOption, ListSection};
use gpui::{AnyElement, Div, FontWeight, div, prelude::*};

use super::{
    Zoom,
    brush::Brush,
    colors,
    sheet::{Sheet, ring},
};

/// What a person is asked for when a message asks for their address, in WhatsApp's words.
const ADDRESS: [&str; 11] = [
    "Name",
    "Phone number",
    "Pin code",
    "Flat or house number",
    "Floor number",
    "Tower number",
    "Building or apartment name",
    "Address",
    "Landmark or area",
    "City",
    "State",
];

/// The opened list of a message, with its options under their titles.
pub(super) fn list_sheet(button: &str, sections: &[ListSection], brush: &Brush) -> AnyElement {
    let sheet = Sheet::new(button.to_owned(), brush).only_shows();
    sections
        .iter()
        .fold(sheet, |sheet, section| {
            let sheet = sheet.heading(&section.title);
            section
                .options
                .iter()
                .fold(sheet, |sheet, row| sheet.part(option(row, brush.zoom)))
        })
        .draw()
}

/// One option: its name, what it means, and the ring that chooses it.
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
                .child(div().font_weight(FontWeight::MEDIUM).child(name.to_owned()))
                .when(!option.note.is_empty(), |words| {
                    words.child(
                        div()
                            .text_size(zoom.px(12.0))
                            .line_height(zoom.px(15.0))
                            .text_color(colors::soft())
                            .child(option.note.clone()),
                    )
                }),
        )
        .child(ring(zoom))
}

/// The fields for an address, as a person fills them in.
pub(super) fn address_sheet(brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let fields = div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(zoom.px(8.0))
        .pt(zoom.px(2.0))
        .px(zoom.px(14.0))
        .pb(zoom.px(12.0))
        .children(ADDRESS.map(|name| {
            div()
                .flex()
                .items_center()
                .h(zoom.px(38.0))
                .px(zoom.px(11.0))
                .border(zoom.px(1.0))
                .border_color(colors::field_line())
                .rounded(zoom.px(8.0))
                .text_color(colors::soft())
                .child(name)
        }));
    Sheet::new("Address", brush)
        .only_shows()
        .part(fields)
        .button("Send address", 0.0)
        .draw()
}
