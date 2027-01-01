//! An order that came in becomes a row of the list that the owner picked for orders.

use std::sync::Arc;

use blank_core::FieldKind;
use blank_db::{
    Database, WhatsAppBy, WhatsAppMessage, WhatsAppNewColumn, WhatsAppOrderRow, WhatsAppOrdered,
};
use blank_protocol::Notice;
use blank_whatsapp::Order;

use super::setup;
use crate::{shared::Shared, whatsapp::flows::answers::behind};

/// Sees that the list for orders has a column that says what was ordered: the one called like
/// the products are, which is made when there is none. Orders are saved without it too, so it is
/// no trouble when the list doesn't take one.
pub(super) async fn has_column(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<()> {
    let Some((account, setup)) = setup::read(db).await? else {
        return Ok(());
    };
    let Some(goes_to) = &setup.orders_go_to else {
        return Ok(());
    };
    let Some(mut list) = db.whatsapp_product_list(Some(goes_to), goes_to).await? else {
        return Ok(());
    };
    let known = setup.products_in.as_deref();
    if known.is_some_and(|known| list.in_table(known).is_some()) {
        return Ok(());
    }
    let name = match &setup.list {
        Some(id) => {
            let products = db.whatsapp_product_list(Some(id), id).await?;
            products.map(|products| products.name)
        }
        None => setup.name,
    };
    let Some(name) = name else {
        return Ok(());
    };
    if list.in_table(&name).is_none() {
        let new = WhatsAppNewColumn {
            name: name.clone(),
            kind: FieldKind::LongText,
        };
        let title = format!("New column: {name}");
        let added = db.whatsapp_add_columns(&list.id, vec![new], title).await?;
        if added.is_some() {
            shared.recheck_people().await;
            shared.tell(Notice::Changed);
        }
        let now = db.whatsapp_product_list(Some(&list.id), goes_to).await?;
        list = now.unwrap_or(list);
    }
    let found = list.in_table(&name).map(str::to_string);
    setup::change(db, &account.id, |setup| setup.products_in = found).await
}

/// Writes it into the list. When there is none, the order stays in the chat alone, and when the
/// list doesn't take it, the chat says so too.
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
        return not_in(db, message, goes_to).await;
    };
    let Some((who, is_theirs)) = behind(db, message).await? else {
        return not_in(db, message, list.name).await;
    };
    let ordered = WhatsAppOrdered {
        products: products(&order),
        products_in: setup.products_in,
        total: order.total.plain(),
        sign: order.total.sign().to_string(),
    };
    let new = db.whatsapp_order_into_list(&message.id, &list.id, ordered, who, is_theirs);
    match new.await {
        Ok(WhatsAppOrderRow::Nothing) => {}
        Ok(WhatsAppOrderRow::Written) => {
            // Everybody sees the new row in the list.
            shared.recheck_people().await;
            shared.tell(Notice::Changed);
        }
        Ok(WhatsAppOrderRow::Refused) => not_in(db, message, list.name).await?,
        Err(error) => {
            // It is tried again. Until that works, the chat says how it stands.
            not_in(db, message, list.name).await?;
            return Err(error);
        }
    }
    Ok(())
}

/// Keeps in the message that the order is missing in this list.
async fn not_in(db: &Database, message: &WhatsAppMessage, list: String) -> anyhow::Result<()> {
    let change = move |message: &mut WhatsAppMessage| {
        if !message.content.0.contains_key("saved_in") {
            message.content.0.insert("not_in".to_string(), list.into());
        }
    };
    db.change_whatsapp_row(WhatsAppBy::Blank, &[&message.id], change)
        .await?;
    Ok(())
}

/// What was ordered, in one line: `2 × Open shelf, 1 × Wall hook`.
fn products(order: &Order) -> String {
    let items = order.items.iter();
    let items = items.map(|item| format!("{} × {}", item.quantity, item.name));
    items.collect::<Vec<_>>().join(", ")
}
