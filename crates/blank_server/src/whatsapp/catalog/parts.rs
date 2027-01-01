//! The catalog at Meta and the parts somebody made of it there, such as all shelves.

use blank_db::{Database, WhatsAppBy};
use blank_protocol::Failure;
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    shared::Shared,
    whatsapp::{
        meta::{Meta, MetaError},
        reading::failed,
    },
};

/// What the part is called that has every product somebody can buy now. Blank makes it itself.
pub(in crate::whatsapp) const IN_STOCK: &str = "all in stock";

/// How many parts are read at once, and the most times.
const AT_ONCE: u32 = 100;
const MOST_TIMES: usize = 20;

/// One part of a catalog.
pub(in crate::whatsapp) struct CatalogPart {
    /// Meta's id of it.
    pub(in crate::whatsapp) id: String,
    pub(in crate::whatsapp) name: String,
}

/// Meta's id of the catalog that an account has, or nothing when it has none.
pub(in crate::whatsapp) async fn connected(
    meta: &Meta<'_>,
    account: &str,
) -> Result<Option<String>, MetaError> {
    let path = format!("{account}/product_catalogs");
    let said = meta
        .ask(Method::GET, &path, &json!({ "fields": "id" }))
        .await?;
    Ok(said["data"][0]["id"].as_str().map(str::to_string))
}

/// Every part of a catalog.
pub(in crate::whatsapp) async fn parts(
    meta: &Meta<'_>,
    catalog: &str,
) -> Result<Vec<CatalogPart>, MetaError> {
    let path = format!("{catalog}/product_sets");
    let mut with = json!({ "fields": "id,name", "limit": AT_ONCE });
    let mut all = Vec::new();
    for _ in 0..MOST_TIMES {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let part = said["data"].as_array().ok_or(MetaError::NoAnswer)?;
        let text = |part: &Value, name: &str| part[name].as_str().map(str::to_string);
        all.extend(part.iter().filter_map(|part| {
            Some(CatalogPart {
                id: text(part, "id")?,
                name: text(part, "name")?,
            })
        }));
        if said["paging"]["next"].is_null() {
            break;
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    Ok(all)
}

/// What the parts are called that somebody can choose besides everything in stock. None while
/// Meta doesn't say.
pub(in crate::whatsapp) async fn names(
    shared: &Shared,
    db: &Database,
) -> Result<Vec<String>, Failure> {
    let sees = db.whatsapp_allows("whatsapp.products", "SELECT").await;
    let account = match shared.database() {
        Some(db) if sees.map_err(failed)? => db.whatsapp_account(WhatsAppBy::Blank).await,
        _ => Ok(None),
    };
    let Some(account) = account.map_err(failed)? else {
        return Ok(Vec::new());
    };
    let asked = async {
        let meta = Meta::of(shared, &account.id)?;
        match connected(&meta, &account.id).await? {
            Some(catalog) => parts(&meta, &catalog).await,
            None => Ok(Vec::new()),
        }
    };
    let names = asked.await.unwrap_or_default().into_iter();
    let names = names.map(|part| part.name);
    Ok(names.filter(|name| name != IN_STOCK).collect())
}
