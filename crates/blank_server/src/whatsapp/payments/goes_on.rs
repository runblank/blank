//! Changes a payment together with its row in the owner's list.

use std::sync::Arc;

use blank_db::{
    Database, WhatsAppAccount, WhatsAppBy, WhatsAppChat, WhatsAppNumber, WhatsAppOrderList,
    WhatsAppPayment,
};
use blank_protocol::Notice;
use blank_whatsapp::rules::address::full_phone;
use serde_json::Value;

use crate::shared::Shared;

/// Changes a payment and its row in the owner's list, and tells the windows when something is
/// different now.
pub(super) async fn goes_on(
    shared: &Arc<Shared>,
    db: &Database,
    order: &str,
    change: impl Fn(&mut WhatsAppPayment) + Send + Sync + 'static,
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
    if same != before {
        super::changed(shared, &after.chat);
    }
    if listed {
        shared.recheck_people().await;
        shared.tell(Notice::Changed);
    }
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
