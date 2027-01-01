//! The pictures of products. They come from the files of the workspace, one after the other, as
//! they are shown.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use blank_whatsapp::{FileRef, Product};
use gpui::{App, Div, Entity, ImageSource, ObjectFit, div, img, prelude::*, px, svg};

use crate::whatsapp::{Frame, chats::Files};

/// How large the picture of a product is in a row.
pub const SMALL: f32 = 28.0;

/// Fetches the pictures of products for a place where none is larger than `width` by `height`.
pub fn product_files(frame: &Frame, width: f32, height: f32, cx: &mut App) -> Entity<Files> {
    let store = frame.store().cloned();
    cx.new(|_| Files::new(store).filling(width, height))
}

/// The picture of a product, or the sign for a picture when it has none.
pub fn product_picture(
    files: &Entity<Files>,
    picture: Option<&FileRef>,
    size: (f32, f32),
    corners: f32,
    cx: &App,
) -> Div {
    let here = picture.and_then(|file| Files::picture(files, file, cx));
    picture_or_sign(picture.is_some(), here, size, corners, cx)
}

/// The box of a product's picture. `here` is the picture as soon as it is read, and a product
/// that `has` none gets the sign for a picture.
pub fn picture_or_sign(
    has: bool,
    here: Option<ImageSource>,
    (width, height): (f32, f32),
    corners: f32,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let sign = (!has).then(|| {
        svg()
            .data(icons::IMAGE)
            .flex_none()
            .size(px(14.0))
            .text_color(colors.soft)
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(width))
        .h(px(height))
        .rounded(px(corners))
        .overflow_hidden()
        .bg(colors.fill)
        .children(sign)
        .children(here.map(|here| {
            img(here)
                .size_full()
                .rounded(px(corners))
                .object_fit(ObjectFit::Cover)
        }))
}

/// The pictures of these products that are here by now.
pub fn pictures_here<'a>(
    files: &Entity<Files>,
    products: impl IntoIterator<Item = &'a Product>,
    cx: &App,
) -> Vec<(FileRef, ImageSource)> {
    let pictures = products.into_iter().filter_map(|it| it.picture.as_ref());
    pictures
        .filter_map(|file| Some((file.clone(), Files::picture(files, file, cx)?)))
        .collect()
}

/// The small picture at the start of a row.
pub fn row_picture(files: &Entity<Files>, picture: Option<&FileRef>, cx: &App) -> Div {
    product_picture(files, picture, (SMALL, SMALL), 4.0, cx)
}
