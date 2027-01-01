//! How the row of a call looks: who it is, how long it has gone on, and its buttons.

use std::time::Duration;

use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::{TextStyles, icons, sizes::CORNER_CONTAINER};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Div, FontWeight, SharedString, div, prelude::*, px,
    svg,
};

/// How often the circle of a ringing call sends out a ring, and how wide that grows.
const PULSE: Duration = Duration::from_millis(1500);
const PULSE_WIDTH: f32 = 11.0;

/// How wide the circle is.
const CIRCLE: f32 = 28.0;

/// The sign at the left of the row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sign {
    /// It rings here.
    Rings,
    /// It rings at the other person.
    Calls,
    /// The two talk.
    Talks,
}

/// The row with its sign, the name over a quiet line, and the time once the two talk. The
/// buttons stand at the right.
pub(super) fn call_row(
    sign: Sign,
    name: SharedString,
    line: String,
    time: Option<String>,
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
        .pl(px(12.0))
        .pr(px(9.0))
        .border_1()
        .border_color(match sign {
            Sign::Rings => colors.status_ok,
            _ => colors.edge,
        })
        .rounded(px(CORNER_CONTAINER))
        .bg(colors.raise)
        .text_color(colors.ink)
        .child(circle(sign, colors))
        .child(names)
        .children(time.map(|time| {
            div()
                .flex_none()
                .ml(px(8.0))
                .text_body()
                .text_color(colors.soft)
                .child(time)
        }))
        .child(div().flex_1())
        .children(buttons)
}

fn circle(sign: Sign, colors: ThemeColors) -> AnyElement {
    let (ground, color, icon) = match sign {
        Sign::Rings => (colors.status_ok, gpui::white(), icons::PHONE_INCOMING),
        Sign::Calls => (colors.fill, colors.soft, icons::PHONE),
        Sign::Talks => (colors.status_ok, gpui::white(), icons::PHONE),
    };
    let circle = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(CIRCLE))
        .rounded_full()
        .bg(ground)
        .child(svg().data(icon).size(px(14.0)).text_color(color));
    if sign != Sign::Rings {
        return circle.into_any_element();
    }
    let pulse = Animation::new(PULSE)
        .repeat()
        .with_easing(|at| 1.0 - (1.0 - at) * (1.0 - at));
    let ring = div().absolute().rounded_full();
    let ring = ring.with_animation("call-rings", pulse, move |ring, at| {
        let width = PULSE_WIDTH * at;
        ring.top(px(-width))
            .left(px(-width))
            .size(px(CIRCLE + 2.0 * width))
            .bg(ground.opacity(0.55 * (1.0 - at)))
    });
    div()
        .relative()
        .flex_none()
        .size(px(CIRCLE))
        .child(ring)
        .child(circle)
        .into_any_element()
}
