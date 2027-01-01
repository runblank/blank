use blank_whatsapp::{Contact, Location};
use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*, svg};

use super::{
    Zoom,
    bubble::{Bubble, button_row, button_words},
    colors,
    phone::icon,
};
use crate::icons;

/// The width of the small map.
const MAP_WIDTH: f32 = 232.0;

/// The ground of the pin, under its line.
const PIN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0"/></svg>"#;

/// A small map with a pin, 232 wide and `high`. It stands for any place: nobody is asked for
/// a real map. In Blank's own dark chats it is dark.
pub fn small_map(high: f32, dark: bool, zoom: Zoom) -> Div {
    let [ground, road, park] = colors::map(dark);
    let layer = |drawing: String, color| {
        svg()
            .data(map_layer(&drawing, high).as_bytes())
            .absolute()
            .inset_0()
            .size_full()
            .text_color(color)
    };
    let pin = |drawing: &[u8], color| {
        svg()
            .data(drawing)
            .absolute()
            .left(zoom.px((MAP_WIDTH - 26.0) / 2.0))
            .top(zoom.px(high / 2.0 - 23.0))
            .size(zoom.px(26.0))
            .text_color(color)
    };
    div()
        .relative()
        .flex_none()
        .w(zoom.px(MAP_WIDTH))
        .h(zoom.px(high))
        .rounded(zoom.px(5.0))
        .bg(ground)
        .child(layer(
            format!(
                r#"<circle cx="204.2" cy="{}" r="39" clip-path="url(#c)"/>"#,
                0.24 * high
            ),
            park,
        ))
        .child(layer(roads(high), road))
        .child(pin(PIN, colors::paper()))
        .child(pin(icons::MAP_PIN, colors::pin()))
}

/// A drawing in the size and with the round corners of a small map.
fn map_layer(drawing: &str, high: f32) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{MAP_WIDTH}" height="{high}" viewBox="0 0 {MAP_WIDTH} {high}"><clipPath id="c"><rect width="{MAP_WIDTH}" height="{high}" rx="5"/></clipPath>{drawing}</svg>"#
    )
}

/// The roads of a small map. Each crosses it at an angle, from one part of the way through to
/// another.
fn roads(high: f32) -> String {
    let road = |(degrees, from, to): (f32, f32, f32)| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let through = MAP_WIDTH * sin + high * cos;
        let corner = |part: f32, side: f32| {
            let (along, aside) = ((part - 0.5) * through, side * MAP_WIDTH * 2.0);
            let x = MAP_WIDTH / 2.0 + along * sin + aside * cos;
            let y = high / 2.0 - along * cos + aside * sin;
            format!("{x:.1} {y:.1}")
        };
        format!(
            r#"<path clip-path="url(#c)" d="M{}L{}L{}L{}Z"/>"#,
            corner(from, -1.0),
            corner(from, 1.0),
            corner(to, 1.0),
            corner(to, -1.0),
        )
    };
    [
        (0.0, 0.46, 0.53),
        (78.0, 0.30, 0.34),
        (82.0, 0.70, 0.73),
        (8.0, 0.78, 0.81),
    ]
    .map(road)
    .concat()
}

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

/// A place sent as a message.
pub(super) fn place(place: &Location, zoom: Zoom) -> AnyElement {
    Bubble::new(zoom)
        .wide()
        .part(small_map(112.0, false, zoom))
        .part(place_words(place.name.clone(), place.address.clone(), zoom))
        .draw()
}

/// The first letters of the first two words of a name.
pub fn first_letters(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect()
}

/// Somebody's contact sent as a message.
pub(super) fn contact(contact: &Contact, zoom: Zoom) -> AnyElement {
    let name = if contact.name.is_empty() {
        "Name"
    } else {
        &contact.name
    };
    let person = div()
        .flex()
        .items_center()
        .gap(zoom.px(10.0))
        .pt(zoom.px(9.0))
        .px(zoom.px(10.0))
        .pb(zoom.px(2.0))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(zoom.px(36.0))
                .rounded_full()
                .bg(colors::person_fill())
                .text_color(colors::icon())
                .text_size(zoom.px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(first_letters(&contact.name)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name.to_owned()),
        )
        .child(icon(icons::CHEVRON_RIGHT, 15.0, colors::ring(), zoom));
    let half = |words: &str| {
        div()
            .flex_1()
            .flex()
            .justify_center()
            .child(button_words(words))
    };
    let buttons = button_row(zoom).child(half("Message")).child(
        half("Save contact")
            .border_l(zoom.px(1.0))
            .border_color(colors::line()),
    );
    Bubble::new(zoom).part(person).button(buttons).draw()
}
