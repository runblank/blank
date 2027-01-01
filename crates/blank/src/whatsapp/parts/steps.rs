//! Steps that somebody does elsewhere, such as at Meta, each with its number.

use blank_theme::ActiveTheme;
use gpui::{App, Div, div, prelude::*, px};

/// The steps one under the other.
pub fn numbered_steps(steps: &[&'static str], cx: &App) -> Div {
    let steps = steps.iter().zip(1..).map(|(step, number)| {
        let number = div()
            .flex_none()
            .w(px(20.0))
            .text_color(cx.theme().colors.hint)
            .child(format!("{number}"));
        let step = div().flex_1().min_w_0().child(*step);
        div().flex().child(number).child(step)
    });
    div().flex().flex_col().gap(px(9.0)).children(steps)
}
