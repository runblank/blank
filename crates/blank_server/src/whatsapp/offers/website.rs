//! What people do on the website after they tapped in an offer. Meta hears that from the website
//! itself, through the Meta Pixel on it, and counts it by itself. Blank only has to know that
//! there is one.

use std::sync::Arc;

use blank_core::{Filter, ListQuery};
use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppFind, WhatsAppTemplate};
use blank_protocol::{
    Failure,
    whatsapp::{CountWebsite, Offers, Part},
};
use blank_whatsapp::Category;
use reqwest::{Method, Url};
use serde_json::{Value, json};

use super::{WEBSITE, standing};
use crate::{
    shared::Shared,
    whatsapp::{
        meta::{Meta, MetaError},
        news, profile,
        reading::failed,
        templates::offer::links_of,
    },
};

/// In how many of the newest offers Blank looks for the address of the website.
const LOOKED_AT: u64 = 50;

/// Counts what people do on the website, once Meta hears of it, or no longer.
pub(in crate::whatsapp) async fn count_website(
    shared: &Arc<Shared>,
    db: &Database,
    asked: CountWebsite,
) -> Result<Offers, Failure> {
    let may = db.whatsapp_allows("whatsapp.templates", "UPDATE").await;
    let account = db.whatsapp_account(WhatsAppBy::Blank).await;
    let (true, Some(account)) = (may.map_err(failed)?, account.map_err(failed)?) else {
        return standing::offers(db).await;
    };
    let website = match asked.on && is_heard(shared, &account).await.unwrap_or(false) {
        true => address(db).await.map_err(failed)?,
        false => None,
    };
    let keep = move |row: &mut WhatsAppAccount| {
        match website {
            Some(website) => row.offers.insert(WEBSITE.to_string(), website.into()),
            None => row.offers.remove(WEBSITE),
        };
    };
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[&account.id], keep);
    kept.await.map_err(failed)?;
    news::changed(shared, &[Part::Offers], None);
    standing::offers(db).await
}

/// Whether a pixel of the same business has told Meta anything yet.
async fn is_heard(shared: &Shared, account: &WhatsAppAccount) -> Result<bool, MetaError> {
    let business = account.business_id.as_ref().ok_or(MetaError::NoKey)?;
    let path = format!("{business}/owned_pixels");
    let with = json!({ "fields": "id,last_fired_time" });
    let meta = Meta::of(shared, &account.id)?;
    let said = meta.ask(Method::GET, &path, &with).await?;
    let pixels = said["data"].as_array().into_iter().flatten();
    Ok(pixels
        .map(|pixel| &pixel["last_fired_time"])
        .any(|last| !matches!(last, Value::Null)))
}

/// The website: where the newest offers lead to, or else the one in the profile of a number.
async fn address(db: &Database) -> anyhow::Result<Option<String>> {
    let offers = Filter {
        column: "category".to_string(),
        keep: vec![Category::Marketing.name().to_string()],
        from: None,
        to: None,
    };
    let newest = WhatsAppFind {
        find: ListQuery {
            filters: vec![offers],
            ..ListQuery::default()
        },
        from: 0,
        count: LOOKED_AT,
    };
    let offers = db.whatsapp_list::<WhatsAppTemplate>((), newest).await?;
    let linked = offers.rows.iter().flat_map(links_of);
    if let Some(host) = linked.filter_map(|link| host(&link)).next() {
        return Ok(Some(host));
    }
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await?;
    let sites = numbers
        .iter()
        .flat_map(|number| profile::known(number).websites);
    Ok(sites.filter_map(|site| host(&site)).next())
}

/// The name of a website without what every address has.
fn host(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_string())
}
