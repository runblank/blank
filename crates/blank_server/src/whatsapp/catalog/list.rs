//! The products as the owner's list has them now, beside what is kept of them.

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

use blank_db::{
    Database, Stored, WhatsAppInCatalog, WhatsAppProduct, WhatsAppProductColumns,
    WhatsAppProductPicture,
};
use blank_whatsapp::catalog::{LONGEST_CODE, ListedProduct, Shop, left_in, price_in};
use serde_json::Value;

use super::pictures;
use crate::shared::Shared;

/// A row of the list as a product. Its picture is as the list has it written.
pub(super) struct Row {
    key: Option<Value>,
    pub(super) product: ListedProduct,
}

/// What a list holds.
pub(super) struct Products {
    pub(super) rows: Vec<Row>,
}

/// Reads the products of a list. Nothing when the list or one of its columns isn't there.
pub(super) async fn products(
    db: &Database,
    list: &str,
    columns: WhatsAppProductColumns,
    currency: &str,
) -> anyhow::Result<Option<Products>> {
    let Some(found) = db.whatsapp_product_rows(list, columns).await? else {
        return Ok(None);
    };
    let text = |written: Option<String>| written.unwrap_or_default().trim().to_string();
    let (mut rows, mut codes) = (Vec::new(), HashSet::new());
    for row in found {
        let fits = |code: &String| code.chars().count() <= LONGEST_CODE && !codes.contains(code);
        let Some(code) = row.code().filter(fits) else {
            continue;
        };
        codes.insert(code.clone());
        rows.push(Row {
            key: row.key,
            product: ListedProduct {
                code,
                name: text(row.name),
                price: price_in(&text(row.price), currency),
                left: left_in(&text(row.stock)),
                about: text(row.about),
                picture: Some(text(row.picture)).filter(|picture| !picture.is_empty()),
            },
        });
    }
    Ok(Some(Products { rows }))
}

/// What is different in the list from what is kept: the products as they are now, and the codes
/// of those that are gone.
pub(super) async fn changes(
    shared: &Arc<Shared>,
    rows: Vec<Row>,
    kept: Vec<WhatsAppInCatalog>,
    shop: &Shop,
) -> (Vec<WhatsAppInCatalog>, Vec<String>) {
    let kept = kept.into_iter();
    let mut kept: BTreeMap<String, WhatsAppInCatalog> =
        kept.map(|kept| (kept.product.code.clone(), kept)).collect();
    let mut changed = Vec::new();
    for row in rows {
        let before = kept.remove(&row.product.code);
        let known = before.as_ref().and_then(|before| before.picture.as_ref());
        let picture = match &row.product.picture {
            Some(written) => pictures::named(shared, written, known).await,
            None => None,
        };
        let now = now(row, picture, before.as_ref(), shop);
        if before.as_ref() != Some(&now) {
            changed.push(now);
        }
    }
    (changed, kept.into_keys().collect())
}

/// A product as it is kept from now on.
fn now(
    Row { key, mut product }: Row,
    picture: Option<WhatsAppProductPicture>,
    before: Option<&WhatsAppInCatalog>,
    shop: &Shop,
) -> WhatsAppInCatalog {
    product.picture = picture.as_ref().map(|picture| picture.name.clone());
    let wanted = product.wanted(shop);
    let old = before.map(|before| &before.product);
    let same = before.is_some_and(|before| before.wanted == wanted);
    let (state, why) = match (&wanted, old) {
        (None, _) => ("not sent", product.lacks().map(str::to_string)),
        // Meta looks again at one that it rejected or didn't take.
        (_, Some(old)) if same || !matches!(old.state.as_str(), "not sent" | "rejected") => {
            (old.state.as_str(), old.why.clone())
        }
        _ => ("in review", None),
    };
    let price = product.price.map(|price| (price.amount, price.currency));
    let (price, currency) = price.unzip();
    WhatsAppInCatalog {
        product: WhatsAppProduct {
            code: product.code,
            name: product.name,
            price,
            in_stock: product.left,
            state: state.to_string(),
            why,
            currency,
            about: product.about,
            picture: picture.as_ref().map(|picture| picture.file.clone()),
            meta_id: old.and_then(|old| old.meta_id.clone()),
            row: key.map(Stored),
            state_at: old.map_or(0, |old| old.state_at),
            changed_at: old.map_or(0, |old| old.changed_at),
        },
        wanted,
        given: before.is_some_and(|before| before.given),
        asked_again: before.is_some_and(|before| before.asked_again),
        picture,
    }
}
