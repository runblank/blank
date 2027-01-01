//! The round picture of a group.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use gpui::{App, Div, ImageSource, ObjectFit, div, img, prelude::*, px, svg};

/// The photo of a group in a circle that is `size` wide, or an icon while it has none.
pub fn group_picture(photo: Option<ImageSource>, size: f32, icon: f32, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let circle = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .overflow_hidden()
        .bg(colors.fill);
    match photo {
        Some(photo) => circle.child(
            img(photo)
                .size_full()
                .rounded_full()
                .object_fit(ObjectFit::Cover),
        ),
        None => circle.child(
            svg()
                .data(icons::USERS)
                .size(px(icon))
                .text_color(colors.soft),
        ),
    }
}
