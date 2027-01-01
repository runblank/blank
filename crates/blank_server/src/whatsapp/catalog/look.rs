//! What a number shows of the catalog and what Meta knows about the business, read at Meta. It
//! can have been set there before Blank, or somewhere else since.

use std::sync::Arc;

use blank_db::{WhatsAppAccount, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{SetBusinessDetails, rules::selling::check_details};
use reqwest::Method;
use serde_json::json;

use super::{details, keeping::shows};
use crate::{
    shared::Shared,
    whatsapp::{meta::Meta, news, templates::copy::why},
};

pub(in crate::whatsapp) async fn look(shared: &Arc<Shared>, number: &WhatsAppNumber) {
    match read(shared, number).await {
        Ok(true) => news::changed(shared, &[Part::Catalog, Part::Number], None),
        Ok(false) => {}
        Err(error) => {
            shared
                .whatsapp
                .missed("what a number sells was not read", &error);
        }
    }
}

/// Gives whether it is something else than before.
async fn read(shared: &Shared, number: &WhatsAppNumber) -> anyhow::Result<bool> {
    let (Some(account), Some(id), Some(db)) =
        (&number.account_id, &number.meta_id, shared.database())
    else {
        return Ok(false);
    };
    let by = WhatsAppBy::Blank;
    let meta = Meta::of(shared, account).map_err(why)?;
    let path = format!("{id}/whatsapp_commerce_settings");
    let said = meta.ask(Method::GET, &path, &json!({})).await;
    let said = &said.map_err(why)?["data"][0];
    let shown = said["is_catalog_visible"].as_bool().unwrap_or(false);
    let cart = said["is_cart_enabled"].as_bool().unwrap_or(true);
    let mut differs = (number.show_catalog, number.show_cart) != (shown, cart);
    if differs {
        let keep = move |row: &mut WhatsAppNumber| shows(row, shown, cart);
        db.change_whatsapp_row(by, &[&number.name], keep).await?;
    }
    if !details::needs_details(number) {
        return Ok(differs);
    }

    let path = format!("{id}/business_compliance_info");
    let said = meta.ask(Method::GET, &path, &json!({})).await;
    let at_meta = SetBusinessDetails::from_meta(&said.map_err(why)?);
    let row = db.whatsapp_row::<WhatsAppAccount>(by, &[account]).await?;
    let known = row.as_ref().and_then(details::known);
    match (at_meta, known) {
        (Some(at_meta), None) => {
            let kept = details::kept(at_meta)?;
            let keep = move |row: &mut WhatsAppAccount| row.details = Some(kept);
            db.change_whatsapp_row(by, &[account], keep).await?;
            differs = true;
        }
        // The number came after somebody told them.
        (None, Some(known)) if check_details(&known).is_empty() => {
            let told = meta.ask(Method::POST, &path, &known.for_meta()).await;
            told.map_err(why)?;
        }
        _ => {}
    }
    Ok(differs)
}
