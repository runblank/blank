//! What a message shows of the catalog: products the business sent, and a question about one.

use blank_theme::ActiveTheme;
use blank_whatsapp::{FileRef, Product};
use gpui::{AnyElement, App, Div, FontWeight, SharedString, div, prelude::*, px};

use super::{Around, pieces::picture};
use crate::whatsapp::{catalog::rows::price, parts::amount::count};

/// How large the picture beside the name of a product is.
const PICTURE: f32 = 44.0;

/// How wide the box with a product is at least.
const BOX_WIDTH: f32 = 250.0;

/// What the chat knows of the catalog beside what stands in its messages.
#[derive(Clone, Default)]
pub struct Shop {
    /// The name customers see above the chat.
    pub business: SharedString,
}

/// How many products there are.
pub fn products(many: usize) -> String {
    match many {
        1 => "1 product".to_string(),
        many => format!("{} products", count(many as u64)),
    }
}

/// A picture with a title and a line beside it, at the top of a message.
pub fn box_with(
    file: Option<&FileRef>,
    title: SharedString,
    line: SharedString,
    around: &Around,
    cx: &App,
) -> Div {
    let source = file.and_then(|file| (around.picture)(file));
    div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .min_w(px(BOX_WIDTH))
        .mt(px(2.0))
        .mb(px(6.0))
        .child(picture(source, PICTURE, PICTURE, cx).my_0())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .line_height(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(cx.theme().colors.soft)
                        .child(line),
                ),
        )
}

/// A product with its price.
pub fn product(product: &Product, around: &Around, cx: &App) -> Div {
    let costs = product.price.as_ref().map(price).unwrap_or_default();
    let name = product.name.clone().into();
    box_with(product.picture.as_ref(), name, costs, around, cx)
}

/// The product a customer asks about, as what they answer to.
pub fn asked_about(asked: &Product, around: &Around, cx: &App) -> AnyElement {
    let colors = cx.theme().colors;
    product(asked, around, cx)
        .py(px(5.0))
        .px(px(8.0))
        .border_l(px(3.0))
        .border_color(colors.main)
        .rounded(px(4.0))
        .bg(colors.bg)
        .into_any_element()
}
