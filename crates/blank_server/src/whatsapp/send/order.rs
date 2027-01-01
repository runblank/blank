//! Tells a customer how far their order is.

use blank_db::{WhatsAppBy, WhatsAppPayment};
use blank_whatsapp::{
    ChangeOrder, Content, OrderState, OrderStatus, Refusal, Sent,
    refusals::{
        chats::sent_already,
        selling::{already_paid, no_cancel_when_paid, order_is_over},
    },
    rules::{
        message::{LONGEST_BODY, LONGEST_FOOTER},
        selling::LONGEST_REASON,
        text::too_long,
    },
};
use serde_json::json;

use super::{pay_to::no_order, put, stands::Stands, whom::Whom};
use crate::whatsapp::functions::{Answer, By, Came, Step, Work, broke, nothing_stops};

pub(in crate::whatsapp) async fn change_order(
    work: &Work,
    with: ChangeOrder,
    step: Step,
) -> Answer<ChangeOrder> {
    let payment = work.db.whatsapp_row(WhatsAppBy::Person, &[&with.order]);
    let payment: Option<WhatsAppPayment> = payment.await.map_err(broke)?;
    let Some(payment) = payment else {
        return Err(vec![no_order()]);
    };
    let whom = Whom::find(work, &payment.chat, None).await?;
    let stands = Stands::now(work).await?;
    let mark = put::mark(&whom, &with);
    let mut found = stands.in_the_way(&whom);
    found.extend(cant_be(work, &payment, with.state));
    let text = match with.text.as_deref().map(str::trim) {
        None | Some("") => with.state.words(&with.order),
        Some(text) => text.to_string(),
    };
    found.extend(too_long("text", &text, LONGEST_BODY));
    found.extend(too_long("footer", &with.footer, LONGEST_FOOTER));
    found.extend(too_long("reason", &with.reason, LONGEST_REASON));
    let content = Content::OrderStatus(OrderStatus {
        order: with.order,
        state: with.state,
        text,
        footer: with.footer,
        reason: with.reason,
    });
    found.extend(stands.only_a_template(&whom, &[&content]));
    let warned = nothing_stops(found)?;
    if step == Step::Check {
        let would = json!({
            "to": whom.name(),
            "number": whom.number.name,
            "messages": [content],
        });
        return Ok((Came::Would(would), warned));
    }

    work.shared.whatsapp.sent.take(work, mark)?;
    // The order takes this step together with the message, and steps back when Meta refuses it.
    let rows = put::put(work, &whom, vec![content], |_| {}).await;
    let rows = rows.inspect_err(|_| work.shared.whatsapp.sent.forget(work, mark))?;
    let Some(first) = rows.into_iter().next() else {
        return Err(broke(anyhow::anyhow!("a message that was added")));
    };
    let (row, more) = put::stands(work, first).await?;
    let gives = Sent {
        message: row.id,
        state: row.state.unwrap_or_default(),
    };
    Ok((Came::Done(gives), warned.into_iter().chain(more).collect()))
}

/// Why this can't be the next state of an order.
fn cant_be(work: &Work, payment: &WhatsAppPayment, next: OrderState) -> Option<Refusal> {
    let now = OrderState::of(&payment.step);
    if let Some(now) = now.filter(|now| now.is_final()) {
        return Some(order_is_over(now));
    }
    if now == Some(next) {
        return Some(sent_already());
    }
    let paid = matches!(payment.state.as_str(), "paid" | "refunded");
    (paid && next == OrderState::Canceled).then(|| match work.by {
        By::Hand => no_cancel_when_paid(),
        By::Agent { .. } => already_paid(),
    })
}
