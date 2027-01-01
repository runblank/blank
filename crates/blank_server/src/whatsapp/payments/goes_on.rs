//! Changes a payment together with its row in the owner's list.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppAccount, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppNumber,
    WhatsAppOrderList, WhatsAppPayment,
};
use blank_protocol::{Notice, whatsapp::Part};
use blank_whatsapp::{OrderState, rules::address::full_phone};
use serde_json::Value;

use crate::{shared::Shared, whatsapp::news};

/// Changes a payment and its row in the owner's list, and tells the windows when something is
/// different now.
pub(super) async fn goes_on(
    shared: &Arc<Shared>,
    db: &Database,
    order: &str,
    change: impl Fn(&mut WhatsAppPayment) + Send + Sync + 'static,
) -> anyhow::Result<()> {
    saying(shared, db, order, change, says).await
}

/// Writes how far the orders are into their rows, when these messages tell the customers.
pub(in crate::whatsapp) async fn steps_told(shared: &Arc<Shared>, rows: &[WhatsAppMessage]) {
    let Some(db) = shared.database() else {
        return;
    };
    let steps = rows.iter().filter_map(order_in);
    for (order, state) in steps.filter_map(|(order, state)| Some((order, state?))) {
        let says = move |_: &WhatsAppPayment, _: &WhatsAppPayment| vec![state.name()];
        if let Err(error) = saying(shared, &db, order, |_| {}, says).await {
            tracing::warn!(reason = %error.root_cause(), "the row of an order stays as it was");
        }
    }
}

/// The order that a message asks to be paid, or whose state it tells. The payment or the step
/// changes together with such a message.
pub(in crate::whatsapp) fn order_in(row: &WhatsAppMessage) -> Option<(&str, Option<OrderState>)> {
    let special = row.content.0.get("special");
    let (kind, holds) = match special {
        Some(special) => (special["kind"].as_str()?, special.as_object()?),
        None => (row.kind.as_str(), &row.content.0),
    };
    let word = |name: &str| holds.get(name).and_then(Value::as_str);
    match kind {
        "payment" => Some((word("order")?, None)),
        "order_status" => Some((word("order")?, OrderState::of(word("state")?))),
        _ => None,
    }
}

/// Changes a payment, and lets the row of its order say these words.
async fn saying(
    shared: &Arc<Shared>,
    db: &Database,
    order: &str,
    change: impl Fn(&mut WhatsAppPayment) + Send + Sync + 'static,
    says: impl Fn(&WhatsAppPayment, &WhatsAppPayment) -> Vec<&'static str> + Send + Sync + 'static,
) -> anyhow::Result<()> {
    let list = list_of(db, order).await?;
    let done = db.whatsapp_payment_goes_on(order, change, says, list);
    let Some((before, after, listed)) = done.await? else {
        return Ok(());
    };
    let same = WhatsAppPayment {
        ask_at: before.ask_at,
        ..after.clone()
    };
    if let Some(at) = after.paid_at.filter(|_| before.paid_at.is_none()) {
        moves_up(shared, db, &after.chat, at).await?;
    }
    if same != before {
        super::changed(shared, &after.chat);
    }
    if listed {
        shared.recheck_people().await;
        shared.tell(Notice::Changed);
    }
    Ok(())
}

/// A payment is news in its chat, as a message is.
pub(super) async fn moves_up(
    shared: &Arc<Shared>,
    db: &Database,
    chat: &str,
    at: i64,
) -> anyhow::Result<()> {
    let newest = move |chat: &mut WhatsAppChat| chat.last_at = chat.last_at.max(at);
    let moved = db.change_whatsapp_row(WhatsAppBy::Blank, &[chat], newest);
    moved.await?;
    news::changed(shared, &[Part::Chats], Some(chat));
    Ok(())
}

/// What the row of an order says once the payment stands differently. A list whose column has
/// no such choice stays as it is.
fn says(before: &WhatsAppPayment, after: &WhatsAppPayment) -> Vec<&'static str> {
    let word = match after.state.as_str() {
        "paid" => "Paid",
        "failed" => "Payment failed",
        "not paid in time" => "Not paid in time",
        "canceled" => "Canceled",
        "refunded" => "Refunded",
        _ => return Vec::new(),
    };
    match before.state == after.state {
        true => Vec::new(),
        false => vec![word],
    }
}

/// Where the row of an order is looked for, and how its customer is known again.
async fn list_of(db: &Database, order: &str) -> anyhow::Result<WhatsAppOrderList> {
    let by = WhatsAppBy::Blank;
    let payment = db.whatsapp_row::<WhatsAppPayment>(by, &[order]).await?;
    let payment = payment.unwrap_or_default();
    let chat = db
        .whatsapp_row::<WhatsAppChat>(by, &[&payment.chat])
        .await?;
    let number = db
        .whatsapp_row::<WhatsAppNumber>(by, &[&payment.number])
        .await?;
    let number = number.unwrap_or_default();
    let account = match &number.account_id {
        Some(id) => db.whatsapp_row::<WhatsAppAccount>(by, &[id]).await?,
        None => None,
    };
    let catalog = account.and_then(|account| account.catalog);
    let saved_in = catalog.and_then(|catalog| catalog.get("orders_go_to").cloned());
    let theirs = chat.and_then(|chat| chat.phone);
    let own = number.phone;
    Ok(WhatsAppOrderList {
        orders_go_to: saved_in
            .as_ref()
            .and_then(Value::as_str)
            .map(str::to_string),
        is_theirs: Arc::new(move |written| theirs.is_some() && full_phone(written, &own) == theirs),
    })
}
