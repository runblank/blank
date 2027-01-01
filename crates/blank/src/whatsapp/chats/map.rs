//! A small drawn map with a pin, for a place that somebody sends. No map is read from
//! anywhere, so nobody learns which place it is.

use blank_theme::{ActiveTheme, ThemeMode};
use blank_ui::icons;
use gpui::{
    App, Bounds, Div, FontWeight, Hsla, PathBuilder, Pixels, Window, canvas, div, point,
    prelude::*, px, relative, rgb, svg,
};

/// The roads from the lowest to the topmost: the way each one is crossed, in degrees from
/// straight up, and where it begins and ends on that way, as a share of it.
const ROADS: [(f32, f32, f32); 4] = [
    (8.0, 0.78, 0.81),
    (82.0, 0.70, 0.73),
    (78.0, 0.30, 0.34),
    (0.0, 0.46, 0.53),
];

/// How wide the park is, as a share of its distance to the farthest corner.
const PARK: f32 = 0.17;

/// The pin's shape alone, filled, to lie under its lines.
const PIN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path stroke="black" d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0"/></svg>"#;

/// The map, 232 by 118. Another size can be set on it.
pub fn map(cx: &App) -> Div {
    let (ground, road, park) = if cx.theme().mode == ThemeMode::Dark {
        (rgb(0x27313a), rgb(0x3a4650), rgb(0x2f4636))
    } else {
        (rgb(0xeef0ec), rgb(0xffffff), rgb(0xcfe3c6))
    };
    let pin = |data: &'static [u8], color| svg().data(data).size(px(26.0)).text_color(color);
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w(px(232.0))
        .h(px(118.0))
        .rounded(px(5.0))
        .overflow_hidden()
        .bg(ground)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_park(bounds, park.into(), window);
                    for (angle, from, to) in ROADS {
                        paint_road(bounds, angle, from, to, road.into(), window);
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .relative()
                .mb(px(20.0))
                .child(pin(PIN, rgb(0xffffff)))
                .child(
                    pin(icons::MAP_PIN, rgb(0xd33b2c))
                        .absolute()
                        .top_0()
                        .left_0(),
                ),
        )
}

/// A round park at the right, near the top.
fn paint_park(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let (wide, high) = (bounds.size.width, bounds.size.height);
    let middle = point(wide * 0.88, high * 0.24);
    let far = f32::from(wide * 0.88).hypot(f32::from(high * 0.76));
    let radius = px(far * PARK);
    let round = Bounds::centered_at(
        bounds.origin + middle,
        gpui::size(radius * 2.0, radius * 2.0),
    );
    window.paint_quad(gpui::fill(round, color).corner_radii(radius));
}

/// One straight road from edge to edge.
fn paint_road(
    bounds: Bounds<Pixels>,
    angle: f32,
    from: f32,
    to: f32,
    color: Hsla,
    window: &mut Window,
) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let (wide, high) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let across = wide * sin.abs() + high * cos.abs();
    let half = wide + high;
    let corner = |share: f32, side: f32| {
        let way = (share - 0.5) * across;
        bounds.center()
            + point(
                px(way * sin + side * half * cos),
                px(-way * cos + side * half * sin),
            )
    };
    let mut road = PathBuilder::fill();
    road.add_polygon(
        &[
            corner(from, -1.0),
            corner(from, 1.0),
            corner(to, 1.0),
            corner(to, -1.0),
        ],
        true,
    );
    if let Ok(road) = road.build() {
        window.paint_path(road, color);
    }
}

/// A place in a message: the map, and its name and address when they are known.
pub fn place(name: &str, address: &str, cx: &App) -> Div {
    let line = |text: &str| div().child(gpui::SharedString::from(text.to_string()));
    div()
        .max_w(relative(1.0))
        .child(map(cx).mt(px(1.0)).mb(px(5.0)))
        .when(!name.is_empty(), |this| {
            this.child(line(name).font_weight(FontWeight::MEDIUM))
        })
        .when(!address.is_empty(), |this| {
            this.child(line(address).text_color(cx.theme().colors.soft))
        })
}
