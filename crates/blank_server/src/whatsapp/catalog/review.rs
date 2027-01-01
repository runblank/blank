//! Asking Meta to look again at a product that it rejected.

use blank_db::{WhatsAppBy, WhatsAppProduct};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{AskProductReview, Stands, refusals::selling::product_not_rejected};
use reqwest::Method;
use serde_json::json;

use super::{parts, setup::Setup};
use crate::whatsapp::{
    files::wont_work,
    functions::{Answer, Came, Step, Work, broke},
    may,
    meta::{Meta, MetaError},
    news,
};

pub(in crate::whatsapp) async fn ask_product_review(
    work: &Work,
    with: AskProductReview,
    step: Step,
) -> Answer<AskProductReview> {
    let code = with.product.trim();
    let by = WhatsAppBy::Person;
    let product = work.db.whatsapp_row::<WhatsAppProduct>(by, &[code]).await;
    let product = product.map_err(broke)?;
    let product = product.ok_or_else(|| vec![wont_work("product", code)])?;
    if product.state != "rejected" {
        return Err(vec![product_not_rejected()]);
    }
    let stands = Stands {
        name: product.name.clone(),
        state: "in review".to_string(),
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(stands)), Vec::new()));
    }

    let state = stands.state.clone();
    let keep = move |row: &mut WhatsAppProduct| row.state.clone_from(&state);
    may::change(&work.db, &[code], keep).await?;
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let account = account.ok_or_else(|| vec![MetaError::NoKey.refusal()])?;
    let asked = async {
        let meta = Meta::of(&work.shared, &account.id)?;
        let known = Setup::of(&account).and_then(|setup| setup.id);
        let catalog = match known {
            Some(id) => Some(id),
            None => parts::connected(&meta, &account.id).await?,
        };
        let catalog = catalog.ok_or(MetaError::NoAnswer)?;
        let id = product.meta_id.as_deref().unwrap_or_default();
        let path = format!("{catalog}/additional_reviews");
        let with = json!({ "product_item_ids": [id] });
        meta.ask(Method::POST, &path, &with).await
    };
    asked.await.map_err(|no| vec![no.refusal()])?;
    let kept = work.db.whatsapp_product_asked_again(code).await;
    kept.map_err(broke)?;
    news::changed(&work.shared, &[Part::Catalog], None);
    Ok((Came::Done(stands), Vec::new()))
}
