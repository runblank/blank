use blank_whatsapp::{Header, OrderState, OrderStatus, PayButton, Payment};
use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button},
    colors,
    said::top,
    sheet::Sheet,
    shop::items,
};

/// A message that asks for the payment of an order.
pub(super) fn payment(
    payment: &Payment,
    header: &Header,
    text: &str,
    footer: &str,
    brush: &Brush,
) -> AnyElement {
    let total = brush.money(payment.total.amount, &payment.total.currency);
    let picture = payment.items.first().and_then(|item| item.picture.as_ref());
    let order = brush.picture_box(
        picture,
        format!("Order {}", payment.order),
        [items(payment.items.len()), format!("Total {total}")],
    );
    let bubble = Bubble::new(brush.zoom);
    let bubble = if *header == Header::None {
        bubble.lower(5.0).part(order)
    } else {
        top(bubble, header, brush).part(order.mt(brush.zoom.px(5.0)))
    };
    let words = match payment.button {
        PayButton::ReviewAndPay => "Review and Pay",
        PayButton::PayNow => "Pay Now",
    };
    bubble
        .text(&Formatted::new(text))
        .footer(footer)
        .button(brush.opens(0, button(None, words, brush.zoom)))
        .draw()
}

/// An order with its sums, as it opens before paying.
pub(super) fn order_sheet(payment: &Payment, brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let currency = &payment.total.currency;
    let small = |words: String| {
        div()
            .flex_none()
            .flex()
            .items_center()
            .min_h(zoom.px(28.0))
            .px(zoom.px(16.0))
            .text_size(zoom.px(12.5))
            .text_color(colors::soft())
            .child(div().flex_1().min_w_0().child(words))
    };
    let goods = payment.items.iter();
    let goods = goods.map(|item| item.price.amount * i64::from(item.quantity));
    let sums = [
        ("Subtotal", Some(goods.sum())),
        (
            "Discount",
            (payment.discount != 0).then_some(payment.discount),
        ),
        (
            "Shipping",
            (payment.delivery != 0).then_some(payment.delivery),
        ),
        ("Tax", Some(payment.tax)),
        ("Total", Some(payment.total.amount)),
    ];
    let sums = sums.into_iter().filter_map(|(name, amount)| {
        let amount = brush.money(amount?, currency);
        let amount = if name == "Discount" {
            format!("-{amount}")
        } else {
            amount
        };
        Some(
            div()
                .flex()
                .justify_between()
                .py(zoom.px(2.0))
                .child(
                    div()
                        .when(name != "Total", |name| name.text_color(colors::soft()))
                        .child(name),
                )
                .child(amount)
                .when(name == "Total", |row| row.font_weight(FontWeight::SEMIBOLD)),
        )
    });
    let sheet = Sheet::new("Order details", brush).part(small(format!("Order {}", payment.order)));
    let sheet = payment.items.iter().fold(sheet, |sheet, item| {
        let price = brush.price(Some(&item.price));
        sheet.part(brush.product_row(
            item.picture.as_ref(),
            &item.name,
            format!("{price}, quantity {}", item.quantity),
        ))
    });
    let sheet = sheet.part(
        div()
            .flex_none()
            .mt(zoom.px(8.0))
            .mx(zoom.px(16.0))
            .children(sums),
    );
    let before = payment.pay_before.zip(brush.words).map(|(at, words)| {
        let (date, time) = ((words.date)(at), (words.time)(at));
        small(format!("Pay before {date} at {time}"))
    });
    match before {
        Some(before) => sheet.part(before),
        None => sheet,
    }
    .button("Continue", 12.0)
    .draw()
}

/// News about an order.
pub(super) fn order_status(
    status: &OrderStatus,
    text: &str,
    footer: &str,
    brush: &Brush,
) -> AnyElement {
    Bubble::new(brush.zoom)
        .lower(5.0)
        .part(state(status, brush))
        .text(&Formatted::new(text))
        .footer(footer)
        .draw()
}

/// The box with an order and how far it is.
fn state(status: &OrderStatus, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let state = match status.state {
        OrderState::Processing => "Processing",
        OrderState::PartiallyShipped => "Partially shipped",
        OrderState::Shipped => "Shipped",
        OrderState::Completed => "Completed",
        OrderState::Canceled => "Canceled",
    };
    div()
        .mx(zoom.px(5.0))
        .mb(zoom.px(6.0))
        .py(zoom.px(7.0))
        .px(zoom.px(9.0))
        .border_l(zoom.px(3.0))
        .border_color(colors::green())
        .rounded(zoom.px(6.0))
        .bg(colors::box_fill())
        .text_size(zoom.px(12.5))
        .line_height(zoom.px(16.0))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(format!("Order {}", status.order))),
        )
        .child(div().text_color(colors::soft()).child(state))
}
