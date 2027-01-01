//! The top of a message that asks for a payment: the order, and how it stands.

use blank_theme::ActiveTheme;
use blank_whatsapp::Payment;
use gpui::{AnyElement, AnyView, App, Div, div, prelude::*, px};

use super::order::{OrderNow, refund_mark, refund_words};
use crate::whatsapp::{
    chats::{Around, box_with, products},
    parts::{StateMark, StateTone},
};

/// How wide the card is at least.
const WIDTH: f32 = 292.0;

/// What the chat knows of an order beside the message that asks for the payment.
#[derive(Clone)]
pub struct OrderHere {
    pub now: OrderNow,
    /// The button that opens what can be done with it.
    pub menu: AnyView,
}

/// The order of a message, with its state and a line under it.
pub fn order_card(payment: &Payment, around: &Around, cx: &App) -> AnyElement {
    let first = payment.items.first();
    let picture = first.and_then(|first| around.product_picture(first));
    let title = format!("Order {}", payment.order).into();
    let line = format!("{}, {}", products(payment.items.len()), payment.total).into();
    let menu = around.order.as_ref().map(|order| {
        let menu = div().flex_none().self_start().mt(px(-4.0)).mr(px(-6.0));
        menu.child(order.menu.clone())
    });
    let now = around.order.as_ref().map(|order| &order.now);
    let state = now.map(|now| {
        let step = now.step.filter(|_| now.was_paid());
        let step = step.map(|step| (StateTone::Still, step.name()));
        let marks = [now.mark()].into_iter().chain(step);
        state_line(marks, now.since(payment.pay_before), cx)
    });
    let refund = now.and_then(|now| now.refund.as_ref());
    let refund = refund.map(|refund| {
        let words = Some(refund_words(refund));
        state_line([refund_mark(refund)], words, cx)
    });
    div()
        .min_w(px(WIDTH))
        .mb(px(6.0))
        .pb(px(3.0))
        .border_b_1()
        .border_color(cx.theme().colors.edge)
        .child(box_with(picture, title, line, around, cx).children(menu))
        .children(state)
        .children(refund)
        .into_any_element()
}

/// Some marks with quiet words behind them.
fn state_line(
    marks: impl IntoIterator<Item = (StateTone, &'static str)>,
    words: Option<String>,
    cx: &App,
) -> Div {
    let words = words.map(|words| {
        let words = div().min_w_0().text_size(px(12.0)).child(words);
        words.text_color(cx.theme().colors.soft)
    });
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .mb(px(5.0))
        .children(
            marks
                .into_iter()
                .map(|(tone, word)| StateMark::new(tone, word)),
        )
        .children(words)
}
