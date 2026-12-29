//! Tooltips: a few quiet words under the pointer when it rests on something.

use std::time::Duration;

use blank_theme::{ActiveTheme, ThemeColors};
use gpui::{
    AnyView, App, Div, IntoElement, Render, RenderOnce, SharedString, Stateful, Window, div,
    prelude::*, px,
};

use crate::TextStyles;
use crate::motion::{Appear, QUICK};

/// How long the pointer rests on an element before its tooltip shows.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(600);

/// The quiet box shown under the pointer.
#[derive(IntoElement)]
pub struct Tooltip {
    words: SharedString,
}

impl Tooltip {
    /// Creates a tooltip holding `words`.
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
        }
    }
}

/// The quiet box that holds a tooltip's words.
fn tooltip_box(words: SharedString, colors: ThemeColors) -> Div {
    div()
        .bg(colors.tag)
        .text_color(colors.on_main)
        .text_meta()
        .py(px(4.0))
        .px(px(8.0))
        .rounded(px(4.0))
        .max_w(px(280.0))
        .whitespace_normal()
        .child(words)
}

impl RenderOnce for Tooltip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        tooltip_box(self.words, cx.theme().colors)
    }
}

/// The view GPUI shows while an element's tooltip stands.
struct TooltipView {
    words: SharedString,
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        Appear::new("tooltip-fade", tooltip_box(self.words.clone(), colors)).duration(QUICK)
    }
}

/// A short way for any element with an id to show a tooltip with given words.
pub trait TooltipExt: Sized {
    /// Shows `words` under the pointer after it rests on the element for 600 ms.
    fn with_tooltip(self, words: impl Into<SharedString>) -> Self;
}

impl TooltipExt for Stateful<Div> {
    fn with_tooltip(self, words: impl Into<SharedString>) -> Self {
        let words: SharedString = words.into();
        self.tooltip(move |_window, cx| {
            let view: AnyView = cx
                .new(|_| TooltipView {
                    words: words.clone(),
                })
                .into();
            view
        })
        .tooltip_show_delay(TOOLTIP_DELAY)
    }
}
