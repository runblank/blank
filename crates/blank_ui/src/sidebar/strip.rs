//! The strips at the top of a window without a sidebar at its left: one that brings a hidden
//! sidebar back, and one that only has the logo.

use blank_theme::{ActiveTheme, ThemeColors};
use gpui::{
    AnyElement, App, Context, Div, FontWeight, SharedString, WindowControlArea, div, prelude::*, px,
};

use super::{Sidebar, SidebarEvent, brand, toggle_button};
use crate::TextStyles;
use crate::sizes::TOP_BAR_HEIGHT;

/// Where the button stands. What is left of it belongs to the window's own buttons.
const BUTTON_AT: f32 = 82.0;
/// Where the logo stands. Only on a Mac the window's buttons are at its left.
const LOGO_AT: f32 = if cfg!(target_os = "macos") {
    88.0
} else {
    16.0
};

/// A strip over the whole width, by which the window is moved.
fn strip(colors: ThemeColors) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .w_full()
        .h(px(TOP_BAR_HEIGHT))
        .pr(px(16.0))
        .bg(colors.bg)
        .border_b_1()
        .border_color(colors.line)
        .window_control_area(WindowControlArea::Drag)
}

/// The strip of a screen that has no sidebar, with only the logo.
pub fn logo_strip(cx: &App) -> Div {
    let colors = cx.theme().colors;
    strip(colors).pl(px(LOGO_AT)).child(brand(colors))
}

impl Sidebar {
    /// The strip that stands there while the sidebar is hidden, with the name of the open
    /// place. It may be `covered` by the sidebar itself.
    pub fn strip(&self, name: SharedString, covered: bool, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        // What the sidebar covers can't be reached.
        let toggle = match covered {
            true => toggle_button().into_any_element(),
            false => self
                .toggle("Show sidebar", || SidebarEvent::Shown, cx)
                .into_any_element(),
        };
        strip(colors)
            .key_context("Sidebar")
            .pl(px(BUTTON_AT))
            .child(toggle)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .ml(px(6.0))
                    .mr(px(16.0))
                    .text_strong()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
                    .child(name),
            )
            .children(self.note_in_strip(cx))
            .into_any_element()
    }
}
