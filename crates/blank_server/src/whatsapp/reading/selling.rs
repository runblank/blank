//! The catalog, payments, and what a business that sells online has to say about itself.

use blank_db::{Database, WhatsAppBy, WhatsAppFind, WhatsAppNumber, WhatsAppProduct};
use blank_protocol::{
    Failure,
    whatsapp::{
        CatalogFrom, CatalogNumber, CatalogSetup, ListOf, Listed, ProductColumns, ProductLine,
        ProductState,
    },
};
use blank_whatsapp::Money;
use serde::Deserialize;
use serde_json::Value;

use super::{failed, file_at, find, list_called, listed};

/// A part of the products of the catalog.
pub(in crate::whatsapp) async fn products(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<ProductLine>, Failure> {
    let part = db.whatsapp_list::<WhatsAppProduct>((), find(asked));
    Ok(listed(part.await.map_err(failed)?, |product| ProductLine {
        price: (product.price.zip(product.currency))
            .map(|(amount, currency)| Money { amount, currency }),
        state: match product.state.as_str() {
            "shown" => ProductState::Shown,
            "in review" => ProductState::InReview,
            "rejected" => ProductState::Rejected,
            _ => ProductState::NotSent,
        },
        code: product.code,
        name: product.name,
        in_stock: product.in_stock.map(i64::from),
        why: product.why,
        picture: product.picture.as_deref().map(file_at),
        description: product.about,
        changed_at: product.changed_at,
    }))
}

/// How the catalog is set up, when it is.
pub(in crate::whatsapp) async fn setup(db: &Database) -> Result<Option<CatalogSetup>, Failure> {
    let by = WhatsAppBy::Person;
    let account = db.whatsapp_account(by).await.map_err(failed)?;
    let Some(catalog) = account.and_then(|account| account.catalog) else {
        return Ok(None);
    };
    let text = |key: &str| catalog.get(key).and_then(Value::as_str);
    let products = match (text("list"), text("name")) {
        (Some(list), _) => {
            let (list, name) = list_called(db, list).await?;
            let columns = catalog.get("columns").map(ProductColumns::deserialize);
            CatalogFrom::List {
                list,
                name,
                columns: columns.and_then(Result::ok).unwrap_or_default(),
            }
        }
        (None, Some(name)) => CatalogFrom::Meta {
            name: name.to_string(),
        },
        (None, None) => return Ok(None),
    };
    let orders_go_to = match text("orders_go_to") {
        Some(list) => Some(list_called(db, list).await?.0),
        None => None,
    };
    let mut not_sent = WhatsAppFind::default();
    not_sent.find.filters.push(blank_core::Filter {
        column: "state".to_string(),
        keep: vec!["not sent".to_string()],
        from: None,
        to: None,
    });
    let not_sent = db.whatsapp_list::<WhatsAppProduct>((), not_sent);
    let numbers = db.whatsapp_numbers(by).await.map_err(failed)?;
    Ok(Some(CatalogSetup {
        products,
        orders_go_to,
        numbers: numbers.into_iter().map(shows).collect(),
        not_sent: not_sent.await.map_err(failed)?.total,
    }))
}

fn shows(number: WhatsAppNumber) -> CatalogNumber {
    CatalogNumber {
        number: number.name,
        shows: number.show_catalog,
        cart: number.show_cart,
        address: number.catalog_link,
    }
}
