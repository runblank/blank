//! How the row of a call looks: who it is, and its buttons.

use std::time::Duration;

use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{TextStyles, icons, sizes::CORNER_CONTAINER};
use gpui::{
    Animation, AnimationExt, AnyElement, App, BoxShadow, Div, FontWeight, SharedString, div,
    prelude::*, px, svg,
};

/// How often the circle of a ringing call sends out a ring, and how wide that grows.
const PULSE: Duration = Duration::from_millis(1500);
const PULSE_WIDTH: f32 = 11.0;

/// The row with its sign and the name over a quiet line. The buttons stand at the right.
pub(super) fn call_row(
    name: SharedString,
    line: String,
    buttons: Vec<AnyElement>,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let names = div()
        .min_w_0()
        .child(
            div()
                .text_body()
                .line_height(px(17.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(name),
        )
        .child(
            div()
                .text_meta()
                .line_height(px(15.0))
                .text_color(colors.soft)
                .truncate()
                .child(line),
        );
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_h(px(46.0))
        .mb(px(8.0))
        .pl(px(12.0))
        .pr(px(9.0))
        .border_1()
        .border_color(colors.status_ok)
        .rounded(px(CORNER_CONTAINER))
        .bg(colors.raise)
        .text_color(colors.ink)
        .child(circle(colors))
        .child(names)
        .child(div().flex_1())
        .children(buttons)
}

/// A phone that sends out rings.
fn circle(colors: ThemeColors) -> impl IntoElement {
    let ground = colors.status_ok;
    let phone = svg().data(icons::PHONE_INCOMING).size(px(14.0));
    let circle = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded_full()
        .bg(ground)
        .child(phone.text_color(gpui::white()));
    let pulse = Animation::new(PULSE)
        .repeat()
        .with_easing(|at| 1.0 - (1.0 - at) * (1.0 - at));
    circle.with_animation("call-rings", pulse, move |circle, at| {
        let ring = BoxShadow::new(px(0.0), px(0.0), ground.opacity(0.55 * (1.0 - at)));
        circle.shadow(vec![ring.spread_radius(px(PULSE_WIDTH * at))])
    })
}
