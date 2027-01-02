//! A voice message: the button that plays it, its wave and how long it is.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, IntoElement, RenderOnce, Window, div, prelude::*,
    px, svg,
};

use crate::whatsapp::parts::when::running;

/// How high the bars of the wave are. Every voice message shows the same ones, since the
/// sound itself is not read.
const WAVE: [f32; 25] = [
    5.0, 9.0, 14.0, 8.0, 12.0, 17.0, 10.0, 6.0, 13.0, 18.0, 11.0, 7.0, 15.0, 9.0, 12.0, 6.0, 10.0,
    16.0, 8.0, 5.0, 11.0, 14.0, 7.0, 9.0, 4.0,
];

/// The line that shows what was said, or hides it again, with the `words` under it while
/// they show.
pub fn what_was_said(
    words: Vec<AnyElement>,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .max_w(px(340.0))
        .child(
            div()
                .id("what-was-said")
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().colors.wait)
                .cursor_pointer()
                .hover(|style| style.underline())
                .on_click(press)
                .child("What was said"),
        )
        .children(words)
}

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A voice message in a bubble.
#[derive(IntoElement)]
pub struct Voice {
    seconds: u64,
    played: Option<f32>,
    press: Press,
}

impl Voice {
    /// A voice message of `seconds`. `press` plays it, or stops it while it plays.
    pub fn new(seconds: u64, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        Self {
            seconds,
            played: None,
            press: Box::new(press),
        }
    }

    /// The share of it that has been heard, while it plays.
    pub fn played(mut self, played: Option<f32>) -> Self {
        self.played = played;
        self
    }
}

impl RenderOnce for Voice {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let heard = self
            .played
            .map_or(0, |share| (share * WAVE.len() as f32).ceil() as usize);
        let sign = if self.played.is_some() {
            icons::SQUARE
        } else {
            icons::PLAY
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .w(px(268.0))
            .max_w_full()
            .mt(px(7.0))
            .mb(px(2.0))
            .child(
                div()
                    .id("play")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .rounded_full()
                    .border_1()
                    .border_color(colors.edge)
                    .bg(colors.bg)
                    .hover(|style| style.bg(colors.btn_over))
                    .cursor_pointer()
                    .on_click(self.press)
                    .child(svg().data(sign).size(px(13.0)).text_color(colors.ink)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_between()
                    .h(px(20.0))
                    .children(WAVE.iter().enumerate().map(|(index, height)| {
                        div()
                            .w(px(3.0))
                            .h(px(*height))
                            .rounded(px(2.0))
                            .bg(if index < heard {
                                colors.main
                            } else {
                                colors.mark
                            })
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(colors.soft)
                    .child(running(self.seconds)),
            )
    }
}
