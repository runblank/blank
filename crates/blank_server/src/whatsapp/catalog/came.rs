//! Orders and questions about products that come in. Meta gives only the codes of the products,
//! so their names and pictures are put in from the catalog.

use std::sync::Arc;

use blank_db::{Database, WhatsAppBy, WhatsAppMessage};
use blank_whatsapp::{Content, OrderItem, Product};
use serde::Deserialize;
use serde_json::Value;

use super::orders;
use crate::{shared::Shared, whatsapp::send};

/// Takes in an order or a question about a product. Meta can tell the same message twice, and
/// then nothing is written again.
pub(in crate::whatsapp) async fn take(
    shared: &Arc<Shared>,
    db: &Database,
    message: &WhatsAppMessage,
) -> anyhow::Result<()> {
    let Some(mut content) = content(message) else {
        return Ok(());
    };
    named(db, message, &mut content).await?;
    match content {
        Content::Order(order) => orders::into_list(shared, db, message, order).await,
        _ => Ok(()),
    }
}

/// Writes into a message what the products in it are called and look like.
async fn named(
    db: &Database,
    message: &WhatsAppMessage,
    content: &mut Content,
) -> anyhow::Result<()> {
    let codes = match &*content {
        Content::Order(order) => {
            let items = order.items.iter().filter(|item| is_bare(item));
            items.filter_map(|item| item.code.clone()).collect()
        }
        Content::Product { product, .. } if product.picture.is_none() => {
            vec![product.code.clone()]
        }
        _ => Vec::new(),
    };
    let known = send::in_catalog(db, codes).await?;
    if known.is_empty() {
        return Ok(());
    }
    match content {
        Content::Order(order) => {
            for item in order.items.iter_mut().filter(|item| is_bare(item)) {
                let product = item.code.as_ref().and_then(|code| known.get(code));
                if let Some(product) = product {
                    item.name.clone_from(&product.name);
                    item.picture.clone_from(&product.picture);
                }
            }
        }
        Content::Product { product, .. } => {
            if let Some(known) = known.get(&product.code) {
                fill_in(product, known);
            }
        }
        _ => {}
    }
    let Value::Object(named) = serde_json::to_value(content)? else {
        return Ok(());
    };
    let change = move |message: &mut WhatsAppMessage| message.content.0 = named;
    db.change_whatsapp_row(WhatsAppBy::Blank, &[&message.id], change)
        .await?;
    Ok(())
}

pub(super) fn content(message: &WhatsAppMessage) -> Option<Content> {
    Content::deserialize(Value::Object(message.content.0.clone())).ok()
}

/// Whether only the code of a product stands in an order.
fn is_bare(item: &OrderItem) -> bool {
    item.code.as_ref() == Some(&item.name)
}

/// What Meta said about the product itself stays.
fn fill_in(product: &mut Product, known: &Product) {
    if product.name == product.code {
        *product = known.clone();
    }
    product.picture.clone_from(&known.picture);
}
