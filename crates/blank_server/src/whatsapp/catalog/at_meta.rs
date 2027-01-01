//! The catalog at Meta: finding or making it, handing products over, and asking how they stand.

use std::collections::HashSet;

use blank_db::{Database, WhatsAppAccount};
use blank_whatsapp::{
    Refusal,
    catalog::{ProductAtMeta, change_at_meta},
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    parts,
    setup::{Setup, change},
};
use crate::whatsapp::{
    functions::broke,
    meta::{Meta, MetaError, MetaNo},
    templates::copy::why,
};

/// How many products are read at once, and the most times.
const AT_ONCE: u32 = 250;
const MOST_TIMES: usize = 400;

/// Meta's number for something that isn't there, or wasn't asked well.
const NOT_THERE: i64 = 100;

/// Why there is no catalog for the products yet.
pub(super) enum NotReady {
    Meta(MetaError),
    Here(anyhow::Error),
}

impl From<MetaError> for NotReady {
    fn from(error: MetaError) -> NotReady {
        NotReady::Meta(error)
    }
}

impl From<anyhow::Error> for NotReady {
    fn from(error: anyhow::Error) -> NotReady {
        NotReady::Here(error)
    }
}

impl NotReady {
    /// For the log.
    pub(super) fn why(self) -> anyhow::Error {
        match self {
            NotReady::Meta(error) => why(error),
            NotReady::Here(error) => error,
        }
    }

    /// For whoever set the catalog up.
    pub(super) fn refusals(self) -> Vec<Refusal> {
        match self {
            NotReady::Meta(error) => vec![error.refusal()],
            NotReady::Here(error) => broke(error),
        }
    }
}

/// Every product of a catalog.
pub(super) async fn products(
    meta: &Meta<'_>,
    catalog: &str,
) -> Result<Vec<ProductAtMeta>, MetaError> {
    let path = format!("{catalog}/products");
    let mut with = json!({ "fields": ProductAtMeta::FIELDS, "limit": AT_ONCE });
    let mut all = Vec::new();
    for _ in 0..MOST_TIMES {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let part = said["data"].as_array().ok_or(MetaError::NoAnswer)?;
        all.extend(part.iter().filter_map(ProductAtMeta::read));
        if said["paging"]["next"].is_null() {
            return Ok(all);
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    // Without the rest, what wasn't read would look as if it were gone.
    Err(MetaError::NoAnswer)
}

/// What a catalog is called.
pub(super) async fn name(meta: &Meta<'_>, catalog: &str) -> Result<String, MetaError> {
    let said = meta
        .ask(Method::GET, catalog, &json!({ "fields": "id,name" }))
        .await?;
    Ok(said["name"].as_str().unwrap_or_default().to_string())
}

/// Hands over what products should be at Meta from now on. Gives Meta's name for the package
/// when it still has to work on it, and the products it didn't take, each with why.
pub(super) async fn give(
    meta: &Meta<'_>,
    catalog: &str,
    products: &[(String, Option<Value>)],
    pictures: &str,
) -> Result<(Option<String>, Vec<(String, String)>), MetaError> {
    let changes = products
        .iter()
        .map(|(code, wanted)| change_at_meta(code, wanted.as_ref(), pictures));
    let with = json!({
        "item_type": "PRODUCT_ITEM",
        "allow_upsert": true,
        "requests": changes.collect::<Vec<_>>(),
    });
    let said = meta
        .ask(Method::POST, &format!("{catalog}/items_batch"), &with)
        .await?;
    let refused = said["validation_status"].as_array().into_iter().flatten();
    let refused = refused.filter_map(|one| {
        let why = one["errors"][0]["message"].as_str()?;
        Some((one["retailer_id"].as_str()?.to_string(), why.to_string()))
    });
    Ok((
        said["handles"][0].as_str().map(str::to_string),
        refused.collect(),
    ))
}

/// What came of a package: the products that Meta didn't take, each with why. Nothing while
/// Meta works on it.
pub(super) async fn package(
    meta: &Meta<'_>,
    catalog: &str,
    package: &str,
) -> Result<Option<Vec<(String, String)>>, MetaError> {
    let path = format!("{catalog}/check_batch_request_status");
    let with = json!({ "handle": package, "load_ids_of_invalid_requests": true });
    let said = match meta.ask(Method::GET, &path, &with).await {
        // Meta forgets a package after a while.
        Err(MetaError::No(MetaNo {
            number: NOT_THERE, ..
        })) => return Ok(Some(Vec::new())),
        said => said?,
    };
    let said = &said["data"][0];
    if !matches!(said["status"].as_str(), Some("finished" | "error")) {
        return Ok(None);
    }
    let wrong = said["errors"].as_array().into_iter().flatten();
    let wrong = wrong.filter_map(|one| {
        let why = one["message"].as_str()?;
        Some((one["id"].as_str()?.to_string(), why.to_string()))
    });
    Ok(Some(wrong.collect()))
}

/// Meta's id of the catalog that has the products of the owner's list. The one the account has
/// is taken when nothing else is in it. Otherwise that one stays as it is, and the account gets
/// a new one.
pub(super) async fn catalog(
    db: &Database,
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    setup: &Setup,
    codes: &HashSet<String>,
) -> Result<String, NotReady> {
    if let Some(id) = &setup.id {
        return Ok(id.clone());
    }
    let connected = parts::connected(meta, &account.id).await?;
    if let Some(id) = &connected {
        let there = products(meta, id).await?;
        if there.iter().all(|product| codes.contains(&product.code)) {
            let has = there.into_iter().map(|product| product.code);
            return Ok(begin(db, account, id.clone(), has.collect()).await?);
        }
    }
    let made = match &setup.made {
        Some(made) => made.clone(),
        None => {
            let made = make(meta, account).await?;
            let kept = made.clone();
            change(db, &account.id, |setup| setup.made = Some(kept)).await?;
            made
        }
    };
    let path = format!("{}/product_catalogs", account.id);
    if let Some(old) = connected.filter(|old| *old != made) {
        let with = json!({ "catalog_id": old });
        meta.ask(Method::DELETE, &path, &with).await?;
    }
    let with = json!({ "catalog_id": made });
    meta.ask(Method::POST, &path, &with).await?;
    Ok(begin(db, account, made, Vec::new()).await?)
}

async fn make(meta: &Meta<'_>, account: &WhatsAppAccount) -> Result<String, MetaError> {
    let business = account.business_id.as_ref().ok_or(MetaError::NoAnswer)?;
    let path = format!("{business}/owned_product_catalogs");
    let with = json!({ "name": account.business, "vertical": "commerce" });
    let said = meta.ask(Method::POST, &path, &with).await?;
    let id = said["id"].as_str().ok_or(MetaError::NoAnswer)?;
    Ok(id.to_string())
}

/// From here on, this catalog has the products. `has` are the codes of those it has already.
async fn begin(
    db: &Database,
    account: &WhatsAppAccount,
    id: String,
    has: Vec<String>,
) -> anyhow::Result<String> {
    db.whatsapp_catalog_is_new(Some(has)).await?;
    let kept = id.clone();
    change(db, &account.id, |setup| {
        setup.id = Some(kept);
        setup.made = None;
    })
    .await?;
    Ok(id)
}
