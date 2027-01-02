//! Lines to click in what floats under a button, and the tick box in them.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_SMALL};
use gpui::{App, Div, ElementId, Stateful, div, prelude::*, px, svg};

/// How wide and high a tick box is.
pub(super) const TICK: f32 = 15.0;

/// One line to click. It is marked while `lit`, for the one the keys are on.
pub fn popup_line(id: impl Into<ElementId>, lit: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.0))
        .h(px(27.0))
        .px(px(9.0))
        .rounded(px(CORNER_SMALL))
        .whitespace_nowrap()
        .cursor_pointer()
        .when(lit, |this| this.bg(colors.hover))
        .hover(move |style| style.bg(colors.hover))
}

/// How a tick box stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tick {
    #[default]
    Empty,
    Ticked,
    /// Some of the lines it stands for are ticked.
    Some,
    /// It can't be ticked.
    Off,
}

/// A tick box that is only drawn, for a line that is clicked as a whole.
pub fn tick_mark(ticked: bool, cx: &App) -> Div {
    tick_box(if ticked { Tick::Ticked } else { Tick::Empty }, cx)
}

/// The same for every way a tick box can stand.
pub fn tick_box(tick: Tick, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let (line, fill, icon) = match tick {
        Tick::Empty => (colors.mark, colors.field, None),
        Tick::Ticked => (colors.main, colors.main, Some(icons::CHECK)),
        Tick::Some => (colors.main, colors.main, Some(icons::MINUS)),
        Tick::Off => (colors.line, colors.shut, None),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(TICK))
        .rounded(px(4.0))
        .border_1()
        .border_color(line)
        .bg(fill)
        .children(icon.map(|icon| {
            let icon = svg().data(icon).flex_none().size(px(TICK));
            icon.text_color(colors.on_main)
        }))
}
