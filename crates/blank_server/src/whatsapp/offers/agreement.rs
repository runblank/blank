//! The agreement that Meta wants before a highest price can be set. Meta sends it by email, and
//! whoever gets it signs it there.

use std::sync::Arc;

use blank_db::{Database, WhatsAppAccount, WhatsAppBy};
use blank_protocol::{
    Failure,
    whatsapp::{Agreement, DoneOr, Part, Signer},
};
use blank_whatsapp::{
    Refusal, refusals::business::offer_terms, rules::offers::check_signer, stops,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    AGREEMENT,
    settings::{AGREEMENTS, stands},
};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        may,
        meta::{Meta, MetaError},
        news,
        reading::failed,
    },
};

/// Has Meta send it, also once more when it got lost.
pub(in crate::whatsapp) async fn send_agreement(
    shared: &Arc<Shared>,
    db: &Database,
    signer: Signer,
) -> Result<DoneOr, Failure> {
    let refused = |refused: Vec<Refusal>| DoneOr {
        refused,
        ..DoneOr::default()
    };
    let account = db.whatsapp_account(WhatsAppBy::Blank).await;
    let Some(account) = account.map_err(failed)? else {
        return Ok(refused(vec![MetaError::NoKey.refusal()]));
    };
    let (name, email) = (signer.name.trim(), signer.email.trim());
    let mut wrong = check_signer(name, email);
    if account.offer_terms_at.is_none() {
        wrong.push(offer_terms());
    }
    if stops(&wrong) {
        return Ok(refused(wrong));
    }
    let now = unix_secs() as i64;
    let waits = json!(Agreement::Waiting {
        name: name.to_string(),
        email: email.to_string(),
        sent_at: now,
        again_at: now,
    });
    let keep = move |row: &mut WhatsAppAccount| {
        row.offers.insert(AGREEMENT.to_string(), waits.clone());
    };
    if let Err(no) = may::change(db, &[&account.id], keep).await {
        return Ok(refused(no));
    }
    let with = json!({ "signer_name": name, "signer_email": email });
    let said = match ask(shared, &account, &with).await {
        Ok(said) => said,
        Err(no) => return Ok(refused(vec![no.refusal()])),
    };
    let keep = move |row: &mut WhatsAppAccount| {
        // The moments count anew with each email.
        let agreement = stands(&said, Agreement::None, now);
        row.offers.insert(AGREEMENT.to_string(), json!(agreement));
    };
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[&account.id], keep);
    let kept = kept.await.map_err(failed)?.unwrap_or_default();
    news::changed(shared, &[Part::Offers], None);
    Ok(DoneOr {
        done: kept.offers.get(AGREEMENT).cloned(),
        ..DoneOr::default()
    })
}

async fn ask(shared: &Shared, account: &WhatsAppAccount, with: &Value) -> Result<Value, MetaError> {
    let business = account.business_id.as_ref().ok_or(MetaError::NoKey)?;
    let path = format!("{business}/{AGREEMENTS}");
    Meta::of(shared, &account.id)?
        .ask(Method::POST, &path, with)
        .await
}
