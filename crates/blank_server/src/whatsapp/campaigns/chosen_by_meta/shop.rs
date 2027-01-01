//! The products that Meta picks for each person: a part of the catalog that it has of the
//! business.

use blank_db::{WhatsAppAccount, WhatsAppCampaign, WhatsAppNumber};
use blank_whatsapp::{ChosenTemplate, Refusal, TemplateKind, ValueFrom};
use reqwest::Method;
use serde_json::{Value, json};

use super::values_of;
use crate::whatsapp::{
    catalog::parts::{self, IN_STOCK},
    files::wont_work,
    meta::{Meta, MetaError},
    profile,
};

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
        let why = Refusal::at("template", "Connect your website at Meta first.");
        return Err(vec![why.next("another template")]);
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
    let Some(catalog) = parts::connected(meta, &account.id).await? else {
        return Ok(None);
    };
    let mut all = parts::parts(meta, &catalog).await?.into_iter();
    if let Some(found) = all.find(|part| part.name == name) {
        return Ok(Some(found.id));
    }
    if name != IN_STOCK {
        return Ok(None);
    }
    let filter = json!({ "availability": { "eq": "in stock" } });
    let with = json!({ "name": name, "filter": filter.to_string() });
    let path = format!("{catalog}/product_sets");
    let said = meta.ask(Method::POST, &path, &with).await?;
    Ok(said["id"].as_str().map(str::to_string))
}
