//! An order that came in becomes a row of the list that the owner picked for orders.

use std::sync::Arc;

use blank_db::{Database, WhatsAppMessage, WhatsAppOrdered};
use blank_protocol::Notice;
use blank_whatsapp::Order;

use super::setup;
use crate::{shared::Shared, whatsapp::flows::answers::behind};

/// Writes it into the list. When there is none, or it doesn't take the order, the order stays in
/// the chat alone.
pub(super) async fn into_list(
    shared: &Arc<Shared>,
    db: &Database,
    message: &WhatsAppMessage,
    order: Order,
) -> anyhow::Result<()> {
    let setup = setup::read(db).await?.map(|(_, setup)| setup);
    let setup = setup.unwrap_or_default();
    let Some(goes_to) = setup.orders_go_to.filter(|_| order.saved_in.is_none()) else {
        return Ok(());
    };
    let Some(list) = db.whatsapp_answer_list(Some(&goes_to), &goes_to).await? else {
        return Ok(());
    };
    let Some((who, is_theirs)) = behind(db, message).await? else {
        return Ok(());
    };
    let ordered = WhatsAppOrdered {
        products: products(&order),
        products_in: setup.products_in,
        total: order.total.plain(),
        sign: order.total.sign().to_string(),
    };
    let new = db.whatsapp_order_into_list(&message.id, &list.id, ordered, who, is_theirs);
    if new.await? {
        // Everybody sees the new row in the list.
        shared.recheck_people().await;
        shared.tell(Notice::Changed);
    }
    Ok(())
}

/// What was ordered, in one line: `2 × Open shelf, 1 × Wall hook`.
fn products(order: &Order) -> String {
    let items = order.items.iter();
    let items = items.map(|item| format!("{} × {}", item.quantity, item.name));
    items.collect::<Vec<_>>().join(", ")
}
