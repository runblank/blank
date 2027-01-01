//! The top of a message that asks for a payment: the order, and how it stands.

use blank_protocol::whatsapp::RefundNow;
use blank_theme::ActiveTheme;
use blank_whatsapp::Payment;
use gpui::{AnyElement, AnyView, App, Div, div, prelude::*, px};

use super::order::{OrderNow, again_line, refund_mark, refund_words};
use crate::whatsapp::{
    chats::{Around, box_with, products, room},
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
        let step = step.map(|step| StateMark::new(StateTone::Still, step.name()));
        state_line(now.mark(), now.since(payment.pay_before), cx).children(step)
    });
    let refunds = now.map_or(&[][..], |now| &now.refunds);
    let again = now.map_or(&[][..], |now| &now.again).iter();
    let again = again.flat_map(|again| {
        let (mark, words) = again_line(again);
        [state_line(mark, words, cx)]
            .into_iter()
            .chain(refund_lines(&again.refunds, cx))
    });
    div()
        .mb(px(6.0))
        .pb(px(3.0))
        .border_b_1()
        .border_color(cx.theme().colors.edge)
        .child(room(WIDTH))
        .child(box_with(picture, title, line, around, cx).children(menu))
        .children(state)
        .children(refund_lines(refunds, cx))
        .children(again)
        .into_any_element()
}

/// A line for each part of a payment that goes back, or went back.
fn refund_lines(refunds: &[RefundNow], cx: &App) -> impl Iterator<Item = Div> {
    let refunds = refunds.iter();
    refunds.map(|refund| state_line(refund_mark(refund), refund_words(refund), cx))
}

/// A mark with quiet words behind it. What comes after them goes on a line of its own when there
/// is no more room.
fn state_line((tone, word): (StateTone, &'static str), words: Option<String>, cx: &App) -> Div {
    let words = words.map(|words| {
        let words = div().min_w_0().text_size(px(12.0)).child(words);
        words.text_color(cx.theme().colors.soft)
    });
    let said = div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(px(8.0))
        .child(StateMark::new(tone, word))
        .children(words);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(8.0))
        .gap_y(px(2.0))
        .mb(px(5.0))
        .child(said)
}
