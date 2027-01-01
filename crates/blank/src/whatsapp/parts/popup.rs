//! What floats under a button or a field: a frame with a thin line and a shadow, placed below
//! the thing it belongs to, or above it where there is no room below.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTAINER};
use gpui::{
    Anchor, AnchoredPositionMode, App, Bounds, BoxShadow, ClickEvent, Div, IntoElement, Pixels,
    Point, anchored, deferred, div, point, prelude::*, px, size,
};

/// The room between a floating frame and what it belongs to.
const GAP: f32 = 4.0;

/// The frame of a floating part. It takes the clicks and scrolling on it.
pub fn popup_frame(cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .occlude()
        .rounded(px(CORNER_CONTAINER))
        .border_1()
        .border_color(colors.edge)
        .bg(colors.raise)
        .shadow(vec![
            BoxShadow::new(px(0.0), px(8.0), colors.shade).blur_radius(px(24.0)),
        ])
        .text_body()
        .text_color(colors.ink)
}

/// Floats `popup` under a thing that is `height` high, over everything else. Make it the last
/// child of that thing, with nothing beside it that takes room below.
pub fn popup_under(height: f32, popup: impl IntoElement) -> impl IntoElement {
    let thing = Bounds::new(point(px(0.0), px(0.0)), size(px(0.0), px(height)));
    div().absolute().top_0().left_0().child(
        deferred(
            anchored()
                .attach(thing, Anchor::BottomLeft)
                .anchor(Anchor::TopLeft)
                .position_mode(AnchoredPositionMode::Local)
                .offset(point(px(0.0), px(GAP)))
                .snap_to_window_with_margin(px(8.0))
                .child(popup),
        )
        .with_priority(2),
    )
}

/// Where the mouse went down for a click. A popup that the same press closed compares it, so
/// that the click doesn't open it again.
pub fn pressed_at(click: &ClickEvent) -> Option<Point<Pixels>> {
    match click {
        ClickEvent::Mouse(click) => Some(click.down.position),
        ClickEvent::Keyboard(_) | ClickEvent::Touch(_) => None,
    }
}
