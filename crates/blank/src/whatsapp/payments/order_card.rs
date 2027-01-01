//! The top of a message that asks for a payment: the order.

use blank_theme::ActiveTheme;
use blank_whatsapp::Payment;
use gpui::{AnyElement, App, div, prelude::*, px};

use crate::whatsapp::chats::{Around, box_with, products};

/// How wide the card is at least.
const WIDTH: f32 = 292.0;

/// The order of a message, with a line under it.
pub fn order_card(payment: &Payment, around: &Around, cx: &App) -> AnyElement {
    let first = payment.items.first();
    let picture = first.and_then(|first| around.product_picture(first));
    let title = format!("Order {}", payment.order).into();
    let line = format!("{}, {}", products(payment.items.len()), payment.total).into();
    div()
        .min_w(px(WIDTH))
        .mb(px(6.0))
        .pb(px(3.0))
        .border_b_1()
        .border_color(cx.theme().colors.edge)
        .child(box_with(picture, title, line, around, cx))
        .into_any_element()
}
