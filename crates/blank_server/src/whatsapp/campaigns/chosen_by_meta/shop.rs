//! The products that Meta picks for each person: a part of the catalog that it has of the
//! business.

use blank_db::{WhatsAppAccount, WhatsAppCampaign, WhatsAppNumber};
use blank_whatsapp::{ChosenTemplate, Refusal, TemplateKind, ValueFrom};
use reqwest::Method;
use serde_json::{Value, json};

use super::values_of;
use crate::whatsapp::{
    files::wont_work,
    meta::{Meta, MetaError},
    profile,
};

/// What the part of a catalog is called that has every product somebody can buy now.
const IN_STOCK: &str = "all in stock";

/// Takes the products out of what is wrong with the values, because Meta picks them.
pub(in crate::whatsapp::campaigns) fn without_products(
    kind: &TemplateKind,
    wrong: &mut Vec<Refusal>,
) {
    if let Some(picks) = ChosenTemplate::picks(kind) {
        let at = format!("values.{picks}");
        wrong.retain(|wrong| wrong.at.as_ref() != Some(&at));
    }
}

/// Puts into `whole`, which Meta is asked with, where the products come from. Does nothing for
/// a template without products.
pub(super) async fn pick(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    row: &WhatsAppCampaign,
    number: &WhatsAppNumber,
    chosen: &ChosenTemplate,
    whole: &mut Value,
) -> Result<(), Vec<Refusal>> {
    let kind = &chosen.template().kind;
    let Some(picks) = ChosenTemplate::picks(kind) else {
        return Ok(());
    };
    let website = profile::known(number).websites.into_iter().next();
    let has_one = matches!(kind, TemplateKind::ProductCarousel(cards) if cards.website);
    if website.is_none() && !has_one {
        // Every product needs a website to open.
        return Err(vec![wont_work(
            "template",
            &row.template.clone().unwrap_or_default(),
        )]);
    }
    let name = match values_of(row).remove(picks) {
        Some(ValueFrom::Text(name)) if !name.trim().is_empty() => name.trim().to_string(),
        _ => IN_STOCK.to_string(),
    };
    let part = part_of(meta, account, &name).await;
    let part = part.map_err(|no| vec![no.refusal()])?;
    let at = format!("values.{picks}");
    let part = part.ok_or_else(|| vec![wont_work(&at, &name)])?;
    chosen.pick_from(&part, &website.unwrap_or_default(), whole);
    Ok(())
}

/// Meta's id of the part of the catalog with this name. Nothing when there is none.
async fn part_of(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    name: &str,
) -> Result<Option<String>, MetaError> {
    let id = |said: &Value| said["id"].as_str().map(str::to_string);
    let path = format!("{}/product_catalogs", account.id);
    let with = json!({ "fields": "id" });
    let said = meta.ask(Method::GET, &path, &with).await?;
    let Some(catalog) = id(&said["data"][0]) else {
        return Ok(None);
    };
    let path = format!("{catalog}/product_sets");
    let mut with = json!({ "fields": "id,name", "limit": 100 });
    loop {
        let said = meta.ask(Method::GET, &path, &with).await?;
        let mut all = said["data"].as_array().into_iter().flatten();
        if let Some(found) = all.find(|one| one["name"] == name) {
            return Ok(id(found));
        }
        if said["paging"]["next"].is_null() {
            break;
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    if name != IN_STOCK {
        return Ok(None);
    }
    let filter = json!({ "availability": { "eq": "in stock" } });
    let with = json!({ "name": name, "filter": filter.to_string() });
    Ok(id(&meta.ask(Method::POST, &path, &with).await?))
}
