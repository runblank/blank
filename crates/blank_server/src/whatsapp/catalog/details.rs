//! What a business that sells online in India says about itself. Customers can open it from the
//! catalog.

use blank_db::{StoredObject, WhatsAppAccount, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{BusinessDetails, Part, Reachable};
use blank_whatsapp::{
    ReachedAt, Refusal, SetBusinessDetails, StillMissing, rules::selling::check_details,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::whatsapp::{
    functions::{Answer, By, Came, Step, Work, broke, not_allowed, nothing_stops},
    may,
    meta::{Meta, MetaError},
    news,
};

/// The country whose law asks for the details.
const INDIA: &str = "+91";

/// An agent can tell them one after the other. Meta gets them once nothing is missing.
pub(in crate::whatsapp) async fn set_business_details(
    work: &Work,
    with: SetBusinessDetails,
    step: Step,
) -> Answer<SetBusinessDetails> {
    let account = work.db.whatsapp_account(WhatsAppBy::Person).await;
    let account = account.map_err(broke)?;
    let account = account.ok_or_else(|| vec![MetaError::NoKey.refusal()])?;
    let by_agent = matches!(work.by, By::Agent { .. });
    let details = match known(&account).filter(|_| by_agent) {
        Some(known) => with.or(known),
        None => with,
    };
    let (empty, wrong): (Vec<Refusal>, Vec<Refusal>) = check_details(&details)
        .into_iter()
        .partition(|refusal| by_agent && refusal.empty);
    let warned = nothing_stops(wrong)?;
    let missing = StillMissing {
        missing: empty.into_iter().filter_map(|refusal| refusal.at).collect(),
    };
    if step == Step::Check {
        return Ok((Came::Would(json!(missing)), warned));
    }

    let new = kept(details.clone()).map_err(broke)?;
    let keep = move |row: &mut WhatsAppAccount| row.details = Some(new.clone());
    may::change(&work.db, &[&account.id], keep.clone()).await?;
    if missing.missing.is_empty() {
        tell(work, &account, &details).await?;
    }
    let by = WhatsAppBy::Person;
    let changed = work.db.change_whatsapp_row(by, &[&account.id], keep);
    changed.await.map_err(broke)?.ok_or_else(not_allowed)?;
    news::changed(&work.shared, &[Part::Catalog, Part::Number], None);
    Ok((Came::Done(missing), warned))
}

/// Tells Meta about every number of the business that the law is about.
async fn tell(
    work: &Work,
    account: &WhatsAppAccount,
    details: &SetBusinessDetails,
) -> Result<(), Vec<Refusal>> {
    let numbers = work.db.whatsapp_numbers(WhatsAppBy::Blank).await;
    let numbers = numbers.map_err(broke)?;
    for number in numbers.iter().filter(|number| needs_details(number)) {
        let Some(id) = &number.meta_id else {
            continue;
        };
        let told = async {
            let meta = Meta::of(&work.shared, &account.id)?;
            let path = format!("{id}/business_compliance_info");
            meta.ask(Method::POST, &path, &details.for_meta()).await
        };
        told.await.map_err(|no| vec![no.refusal()])?;
    }
    Ok(())
}

/// Whether the business has to say something about itself before this number shows a catalog.
pub(super) fn needs_details(number: &WhatsAppNumber) -> bool {
    number.phone.starts_with(INDIA) && number.state != "disconnected"
}

/// What is known already.
pub(super) fn known(account: &WhatsAppAccount) -> Option<SetBusinessDetails> {
    let kept = Value::Object(account.details.as_ref()?.0.clone());
    let kept = BusinessDetails::deserialize(kept).ok()?;
    let reached = |kept: Reachable| ReachedAt {
        name: kept.name,
        email: kept.email,
        phone: kept.mobile,
        landline: kept.landline,
    };
    Some(SetBusinessDetails {
        legal_name: kept.legal_name,
        kind: kept.kind,
        registered: Some(kept.registered),
        grievance_officer: reached(kept.grievance_officer),
        care: reached(kept.care),
    })
}

/// The same as it is kept with the account.
pub(super) fn kept(details: SetBusinessDetails) -> anyhow::Result<StoredObject> {
    let trimmed = |text: String| text.trim().to_string();
    let reached = |given: ReachedAt| Reachable {
        name: trimmed(given.name),
        email: trimmed(given.email),
        landline: trimmed(given.landline),
        mobile: trimmed(given.phone),
    };
    let registered = !details.may_be_unregistered() || details.registered.unwrap_or(true);
    let details = json!(BusinessDetails {
        legal_name: trimmed(details.legal_name),
        kind: trimmed(details.kind),
        registered,
        grievance_officer: reached(details.grievance_officer),
        care: reached(details.care),
    });
    Ok(serde_json::from_value(details)?)
}
