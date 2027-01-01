//! How one filter looks in its row.

use blank_theme::ActiveTheme;
use blank_ui::{
    TextStyles, icons,
    sizes::{CORNER_CONTROL, CORNER_SMALL},
};
use gpui::{App, BoxShadow, ClickEvent, Div, Stateful, Window, div, prelude::*, px, svg};

use super::filter::{Filter, Picked};

/// How high a filter is.
pub const CHIP_HEIGHT: f32 = 28.0;

/// A filter that isn't set: its title and an arrow. `open` draws a ring around it.
pub fn filter_chip(
    filter: &Filter,
    open: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    chip_frame(filter, open, cx)
        .gap(px(6.0))
        .pl(px(10.0))
        .pr(px(8.0))
        .on_click(toggle)
        .child(filter.title.clone())
        .child(
            svg()
                .data(icons::CHEVRON_DOWN)
                .size(px(13.0))
                .text_color(cx.theme().colors.soft),
        )
}

/// A filter that is set: its title, what is picked, and a cross that clears it.
pub fn set_filter_chip(
    filter: &Filter,
    picked: &Picked,
    open: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    clear: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let title = div().flex_none().text_color(colors.soft);
    let words = div()
        .id("words")
        .flex()
        .items_center()
        .gap(px(5.0))
        .h_full()
        // Days stand there whole: cut off they would lose their year.
        .when(matches!(picked, Picked::Values(_)), |words| {
            words.max_w(px(230.0))
        })
        .pl(px(10.0))
        .pr(px(3.0))
        .on_click(toggle)
        .child(title.child(format!("{}:", filter.title)))
        .child(div().min_w_0().truncate().child(picked.words()));
    let cross = div()
        .id("clear")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(CORNER_SMALL))
        .hover(move |style| style.bg(colors.fill))
        .on_click(clear)
        .child(svg().data(icons::X).size(px(11.0)).text_color(colors.soft));
    chip_frame(filter, open, cx)
        .pr(px(3.0))
        .child(words)
        .child(cross)
}

fn chip_frame(filter: &Filter, open: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(filter.key.clone())
        .flex()
        .items_center()
        .h(px(CHIP_HEIGHT))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(if open { colors.focus } else { colors.edge })
        .bg(colors.btn)
        .cursor_pointer()
        .whitespace_nowrap()
        .text_body()
        .text_color(colors.ink)
        .hover(move |style| style.bg(colors.btn_over))
        .when(open, |this| {
            this.shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
            ])
        })
}
