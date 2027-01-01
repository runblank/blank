//! What a message shows of the catalog: products the business sent, a question about one, and an
//! order.

use std::{collections::HashMap, rc::Rc};

use blank_protocol::whatsapp::ProductLine;
use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::{FileRef, Order, OrderItem, Product};
use gpui::{AnyElement, App, Div, FontWeight, SharedString, div, prelude::*, px, svg};

use super::{Around, Pressed, pieces::room};
use crate::whatsapp::{
    catalog::{
        picture::picture_or_sign,
        rows::{SOLD_OUT, price},
    },
    parts::amount::count,
};

/// How large the picture beside the name of a product is, and in a line of an order.
const PICTURE: f32 = 44.0;
const SMALL: f32 = 28.0;

/// How wide the box with a product and an order are at least.
const BOX_WIDTH: f32 = 250.0;
const ORDER_WIDTH: f32 = 372.0;

/// What the chat knows of the catalog beside what stands in its messages.
#[derive(Clone, Default)]
pub struct Shop {
    /// The name customers see above the chat.
    pub business: SharedString,
    /// The ordered products as they are in the catalog now, by their codes.
    pub products: Rc<HashMap<String, ProductLine>>,
    /// The chat is on a number that can ask for a payment.
    pub takes_payment: bool,
}

/// How many products there are.
pub fn products(many: usize) -> String {
    match many {
        1 => "1 product".to_string(),
        many => format!("{} products", count(many as u64)),
    }
}

/// The square picture of a product in a message.
fn product_picture(
    file: Option<&FileRef>,
    size: f32,
    corners: f32,
    around: &Around,
    cx: &App,
) -> Div {
    let here = file.and_then(|file| (around.picture)(file));
    picture_or_sign(file.is_some(), here, (size, size), corners, cx)
}

/// A picture with a title and a line beside it, at the top of a message.
pub fn box_with(
    file: Option<&FileRef>,
    title: SharedString,
    line: SharedString,
    around: &Around,
    cx: &App,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .mt(px(2.0))
        .mb(px(6.0))
        .child(product_picture(file, PICTURE, 5.0, around, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(room(BOX_WIDTH - PICTURE - 9.0))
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

/// Says in red that a product of the message was missing when it went out.
pub fn left_out(words: SharedString, cx: &App) -> AnyElement {
    let colors = cx.theme().colors;
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(5.0))
        .mt(px(2.0))
        .text_size(px(11.0))
        .line_height(px(14.0))
        .text_color(colors.bad)
        .child(
            svg()
                .data(icons::CIRCLE_ALERT)
                .flex_none()
                .size(px(13.0))
                .text_color(colors.bad),
        )
        .child(div().min_w_0().child(words))
        .into_any_element()
}

/// The products somebody ordered, and what they cost together.
pub fn order(order: &Order, around: &Around, cx: &App) -> AnyElement {
    let colors = cx.theme().colors;
    let title = div().mt(px(1.0)).mb(px(4.0));
    let total = div()
        .flex()
        .justify_between()
        .mt(px(5.0))
        .mb(px(4.0))
        .pt(px(7.0))
        .pb(px(2.0))
        .border_t_1()
        .border_color(colors.edge)
        .font_weight(FontWeight::SEMIBOLD)
        .child("Total")
        .child(price(&order.total));
    div()
        .child(room(ORDER_WIDTH))
        .child(
            title
                .font_weight(FontWeight::SEMIBOLD)
                .child("Order from the catalog"),
        )
        .children(order.items.iter().map(|item| ordered(item, around, cx)))
        .child(total)
        .into_any_element()
}

/// One line of an order, and in red how many are left when it wants more.
fn ordered(item: &OrderItem, around: &Around, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let now = item.code.as_ref();
    let now = now.and_then(|code| around.shop.products.get(code));
    // Meta only says the code of what was ordered.
    let unnamed = item.code.as_ref() == Some(&item.name);
    let name = now.filter(|_| unnamed).map_or(&item.name, |now| &now.name);
    let file = around.product_picture(item);
    let left = now.and_then(|now| now.in_stock);
    let too_few = match left {
        Some(left) if left <= 0 => Some(SOLD_OUT.to_string()),
        Some(left) if left < i64::from(item.quantity) => Some(format!("{left} in stock")),
        _ => None,
    };
    div()
        .flex()
        .items_center()
        .gap(px(9.0))
        .min_h(px(34.0))
        .child(product_picture(file, SMALL, 4.0, around, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(name.clone()),
        )
        .children(too_few.map(|words| {
            let words = div().flex_none().text_size(px(12.0)).child(words);
            words.text_color(colors.bad)
        }))
        .child(div().flex_none().text_color(colors.soft).child(format!(
            "{} × {}",
            item.quantity,
            price(&item.price)
        )))
}

/// What can be done with an order: ask for the payment, and see the row it became.
pub fn order_buttons(order: &Order, around: &Around, cx: &App) -> Option<AnyElement> {
    let pressed = &around.pressed;
    let pay = around.shop.takes_payment.then(|| {
        let pressed = pressed.clone();
        Button::new("ask-for-payment", "Ask for payment")
            .plain()
            .on_click(move |_, window, cx| pressed(Pressed::AskForPayment, window, cx))
    });
    let saved = order.saved_in.as_ref().zip(order.row.clone());
    let saved = saved.map(|(name, row)| {
        let pressed = pressed.clone();
        let sign = svg().data(icons::CHECK).flex_none().size(px(14.0));
        div()
            .id("order-saved")
            .flex()
            .items_center()
            .gap(px(9.0))
            .h(px(28.0))
            .px(px(12.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().colors.fill))
            .font_weight(FontWeight::MEDIUM)
            .on_click(move |_, window, cx| {
                pressed(Pressed::OpenOrder(row.clone()), window, cx);
            })
            .child(sign.text_color(cx.theme().colors.status_ok))
            .child(format!("Saved in {name}"))
    });
    if pay.is_none() && saved.is_none() {
        return None;
    }
    let row = div().flex().gap(px(6.0)).mt(px(8.0)).mb(px(2.0));
    Some(row.children(pay).children(saved).into_any_element())
}
