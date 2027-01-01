//! Products that were chosen, as the windows show them: one under the other, and in the boxes
//! of their sections.

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, icons,
    sizes::{CORNER_CONTAINER, CORNER_SMALL},
};
use blank_whatsapp::Product;
use gpui::{App, Div, Entity, FontWeight, Window, div, prelude::*, px, svg};

use super::{picture::row_picture, rows::price};
use crate::whatsapp::chats::Files;

/// The most sections the products of one message can stand in.
pub const MOST_SECTIONS: usize = 10;

/// One chosen product: its picture, its name, what it costs and the cross that takes it away.
pub fn chosen_row(
    at: &str,
    files: &Entity<Files>,
    product: &Product,
    remove: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let cross = div()
        .id(format!("remove-{at}"))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(22.0))
        .ml(px(5.0))
        .mr(px(-5.0))
        .rounded(px(CORNER_SMALL))
        .cursor_pointer()
        .hover(move |style| style.bg(colors.fill))
        .on_click(move |_, window, cx| remove(window, cx))
        .child(svg().data(icons::X).size(px(12.0)).text_color(colors.soft));
    let name = div().flex_1().min_w_0().truncate();
    let costs = product.price.as_ref();
    div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .min_h(px(34.0))
        .child(row_picture(files, product.picture.as_ref(), cx))
        .child(
            name.font_weight(FontWeight::MEDIUM)
                .child(product.name.clone()),
        )
        .children(costs.map(|costs| div().flex_none().child(price(costs))))
        .child(cross)
}

/// The box of a section: the field for its title, the cross that takes it away, and `lines`
/// below them.
pub fn section_box(
    title: impl IntoElement,
    cross: Option<Button>,
    lines: impl IntoElement,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let top = div()
        .flex()
        .items_end()
        .gap(px(6.0))
        .mb(px(12.0))
        .child(div().flex_1().min_w_0().child(title))
        .children(cross.map(|cross| div().pb(px(1.0)).child(cross)));
    div()
        .pt(px(12.0))
        .px(px(12.0))
        .pb(px(8.0))
        .rounded(px(CORNER_CONTAINER))
        .border_1()
        .border_color(colors.edge)
        .bg(colors.bg)
        .child(top)
        .child(lines)
}

/// The line under the sections: the button that adds one more, and how many products there are
/// of those there can be.
pub fn under_sections(add: Button, count: usize, most: usize, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .text_color(cx.theme().colors.soft)
        .child(add)
        .child(format!("{count} of {most} products"))
}
