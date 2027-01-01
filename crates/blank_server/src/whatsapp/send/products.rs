//! The products in a message, as the catalog has them now.

use std::collections::BTreeMap;

use blank_core::Filter;
use blank_db::{Database, WhatsAppFind, WhatsAppMessage, WhatsAppProduct};
use blank_whatsapp::{Content, FileRef, Money, Product, Refusal, refusals::selling};
use serde::Deserialize;
use serde_json::Value;

use crate::whatsapp::functions::{Work, broke};

/// The most products one message can name, in all its parts.
const MOST: u64 = 200;

/// Those of these products that can be bought now, by their codes.
pub(in crate::whatsapp) async fn for_sale(
    db: &Database,
    codes: Vec<String>,
) -> anyhow::Result<BTreeMap<String, Product>> {
    let rows = rows(db, codes).await?.into_iter();
    let bought = rows.filter(can_be_bought);
    Ok(bought.map(|row| (row.code.clone(), product(row))).collect())
}

/// These products, also those that can't be bought now, by their codes.
pub(in crate::whatsapp) async fn in_catalog(
    db: &Database,
    codes: Vec<String>,
) -> anyhow::Result<BTreeMap<String, Product>> {
    let rows = rows(db, codes).await?.into_iter();
    Ok(rows.map(|row| (row.code.clone(), product(row))).collect())
}

/// The rows of these products.
pub(super) async fn rows(
    db: &Database,
    codes: Vec<String>,
) -> anyhow::Result<Vec<WhatsAppProduct>> {
    if codes.is_empty() {
        return Ok(Vec::new());
    }
    Ok(db.whatsapp_list((), with_codes(codes)).await?.rows)
}

fn with_codes(codes: Vec<String>) -> WhatsAppFind {
    let mut find = WhatsAppFind {
        count: MOST,
        ..WhatsAppFind::default()
    };
    find.find.filters.push(Filter {
        column: "code".to_string(),
        keep: codes,
        from: None,
        to: None,
    });
    find
}

/// Puts the catalog's own word for every product of a message in its place. Gives what is
/// sold out or not there.
pub(super) async fn look_up(
    work: &Work,
    content: &mut Content,
) -> Result<Vec<Refusal>, Vec<Refusal>> {
    if let Content::Catalog {
        product, products, ..
    } = content
    {
        whole_catalog(work, product, products).await?;
    }
    let (at, all) = products_of(content);
    let codes = all.iter().map(|product| product.code.clone()).collect();
    let known = for_sale(&work.db, codes).await.map_err(broke)?;
    let mut gone = Vec::new();
    for product in all {
        match known.get(&product.code) {
            Some(known) => *product = known.clone(),
            None => {
                let called = if product.name.is_empty() {
                    &product.code
                } else {
                    &product.name
                };
                let why = selling::product_is_gone(called);
                gone.push(Refusal {
                    at: Some(at.to_string()),
                    ..why
                });
            }
        }
    }
    Ok(gone)
}

/// Takes those products out of a list in a message that can't be bought any more since somebody
/// wrote it. Gives what is said about them. When none is left, all stay, and Meta says no.
pub(super) async fn leave_out(
    db: &Database,
    message: &mut WhatsAppMessage,
) -> anyhow::Result<Option<String>> {
    if message.kind != "products" {
        return Ok(None);
    }
    let content = Value::Object(message.content.0.clone());
    let Ok(mut content) = Content::deserialize(content) else {
        return Ok(None);
    };
    let (_, all) = products_of(&mut content);
    let codes = all.iter().map(|product| product.code.clone()).collect();
    let known = for_sale(db, codes).await?;
    let Content::Products { sections, .. } = &mut content else {
        return Ok(None);
    };
    let mut said = Vec::new();
    for section in sections.iter_mut() {
        section.products.retain(|product| {
            let stays = known.contains_key(&product.code);
            if !stays {
                said.push(selling::product_left_out(&product.name));
            }
            stays
        });
    }
    sections.retain(|section| !section.products.is_empty());
    if sections.is_empty() || said.is_empty() {
        return Ok(None);
    }
    if let Value::Object(content) = serde_json::to_value(content)? {
        message.content.0 = content;
    }
    Ok(Some(said.join(" ")))
}

/// How many products the catalog shows, and one whose picture stands for it.
async fn whole_catalog(
    work: &Work,
    product: &mut Option<Product>,
    count: &mut u32,
) -> Result<(), Vec<Refusal>> {
    let mut find = with_codes(Vec::new());
    find.find.filters[0].column = "state".to_string();
    find.find.filters[0].keep = vec!["shown".to_string()];
    let found = work.db.whatsapp_list::<WhatsAppProduct>((), find).await;
    let found = found.map_err(broke)?;
    *count = found.total.try_into().unwrap_or(u32::MAX);
    if product.is_none() {
        *product = found
            .rows
            .into_iter()
            .find(can_be_bought)
            .map(self::product);
    }
    Ok(())
}

/// Every product in a message, and the field of the form they stand in.
fn products_of(content: &mut Content) -> (&'static str, Vec<&mut Product>) {
    match content {
        Content::Product { product, .. } => ("product", vec![product]),
        Content::Catalog { product, .. } => ("product", product.iter_mut().collect()),
        Content::ProductCards { products, .. } => ("products", products.iter_mut().collect()),
        Content::Products { sections, .. } => {
            let sections = sections.iter_mut();
            let all = sections.flat_map(|section| &mut section.products);
            ("sections", all.collect())
        }
        _ => ("", Vec::new()),
    }
}

fn can_be_bought(row: &WhatsAppProduct) -> bool {
    row.state == "shown" && row.in_stock.is_none_or(|left| left > 0)
}

fn product(row: WhatsAppProduct) -> Product {
    let picture = picture(&row);
    let price = row.price.zip(row.currency);
    Product {
        price: price.map(|(amount, currency)| Money { amount, currency }),
        picture,
        code: row.code,
        name: row.name,
        description: row.about,
    }
}

/// Where the picture of a product lies, when it has one.
pub(super) fn picture(row: &WhatsAppProduct) -> Option<FileRef> {
    let path = row.picture.clone()?;
    Some(FileRef {
        name: path.rsplit('/').next().unwrap_or_default().to_string(),
        path: Some(path),
        ..FileRef::default()
    })
}
