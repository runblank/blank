//! The lines between the bubbles of a chat: where a day begins, and what happened to the
//! chat itself.

use blank_theme::ActiveTheme;
use gpui::{
    App, FontWeight, HighlightStyle, IntoElement, RenderOnce, SharedString, StyledText, Window,
    div, prelude::*, px, svg,
};

/// Where a day begins: `Today, on` and the number the chat is on, between two thin lines.
#[derive(IntoElement)]
pub struct DayLine {
    day: SharedString,
    number: SharedString,
}

impl DayLine {
    /// `day` as [`When::day_line`](crate::whatsapp::parts::When::day_line) writes it.
    pub fn new(day: impl Into<SharedString>, number: impl Into<SharedString>) -> Self {
        Self {
            day: day.into(),
            number: number.into(),
        }
    }
}

impl RenderOnce for DayLine {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let line = || div().flex_1().h(px(1.0)).bg(colors.line);
        let words = format!("{}, on {}", self.day, self.number);
        let number = words.len() - self.number.len()..words.len();
        let strong = HighlightStyle {
            font_weight: Some(FontWeight(550.0)),
            color: Some(colors.ink),
            ..HighlightStyle::default()
        };
        let words = StyledText::new(words).with_highlights([(number, strong)]);
        div()
            .flex()
            .items_center()
            .w_full()
            .gap(px(10.0))
            .pt(px(10.0))
            .pb(px(4.0))
            .text_size(px(12.0))
            .line_height(px(20.0))
            .text_color(colors.soft)
            .child(line())
            .child(div().flex_none().child(words))
            .child(line())
    }
}

/// What happened to the chat itself, such as a block: an icon and words in the middle.
#[derive(IntoElement)]
pub struct NewsLine {
    icon: &'static [u8],
    words: SharedString,
}

impl NewsLine {
    pub fn new(icon: &'static [u8], words: impl Into<SharedString>) -> Self {
        Self {
            icon,
            words: words.into(),
        }
    }
}

impl RenderOnce for NewsLine {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .gap(px(6.0))
            .pt(px(12.0))
            .pb(px(4.0))
            .text_size(px(12.0))
            .line_height(px(20.0))
            .text_color(colors.soft)
            .child(
                svg()
                    .data(self.icon)
                    .flex_none()
                    .size(px(13.0))
                    .text_color(colors.soft),
            )
            .child(div().min_w_0().child(self.words))
    }
}
