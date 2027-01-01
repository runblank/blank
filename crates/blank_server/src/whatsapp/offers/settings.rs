//! What is set for offers, as Meta has it. Somebody can change it there too, so Blank asks.

use std::sync::Arc;

use blank_db::{Database, WhatsAppAccount, WhatsAppBy};
use blank_protocol::whatsapp::{Agreement, Part};
use blank_whatsapp::OfferChanges;
use reqwest::Method;
use serde_json::{Value, json};

use super::{AGREEMENT, CHANGES, META_CHOOSES, kept, usual};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        meta::{Meta, MetaError},
        news,
    },
};

/// Where Meta keeps the agreement that a highest price needs.
pub(super) const AGREEMENTS: &str = "max_price_agreements";

/// How long Meta wants between two emails with the agreement, in seconds.
pub(super) const SENT_AGAIN_AFTER: i64 = 5 * 60;

/// How Meta says that a business may let it choose the people.
const CHOOSES: &str = "campaign_api_onboarding_status";

/// Meta's number for something that it doesn't have for this business.
const NOT_FOR_YOU: i64 = 100;

/// Asks Meta what is set for offers, and keeps it. An error means that Meta wasn't reached.
pub(in crate::whatsapp) async fn look(
    shared: &Arc<Shared>,
    db: &Database,
    meta: &Meta<'_>,
    account: &str,
) -> Result<(), MetaError> {
    let by = WhatsAppBy::Blank;
    let found = db.whatsapp_row::<WhatsAppAccount>(by, &[account]).await;
    let Some(found) = found.map_err(|_| MetaError::NotReached)? else {
        return Ok(());
    };
    let changes = field(meta, account, OfferChanges::AT_META).await?;
    let changes = changes.and_then(|said| usual(&found).read(&said));
    let chooses = meta
        .ask(Method::GET, account, &json!({ "fields": CHOOSES }))
        .await;
    let chooses = can_choose(chooses)?;
    let agreement = match &found.business_id {
        Some(business) => {
            let path = format!("{business}/{AGREEMENTS}");
            said(meta.ask(Method::GET, &path, &json!({})).await)?
        }
        None => None,
    };
    let now = unix_secs() as i64;
    let keep = move |row: &mut WhatsAppAccount| {
        if let Some(changes) = changes {
            row.offers.insert(CHANGES.to_string(), json!(changes));
        }
        if let Some(said) = &agreement {
            let agreement = stands(said, kept(row, AGREEMENT).unwrap_or_default(), now);
            row.offers.insert(AGREEMENT.to_string(), json!(agreement));
        }
        if let Some(chooses) = chooses {
            row.offers.insert(META_CHOOSES.to_string(), chooses.into());
        }
    };
    let kept = db.change_whatsapp_row(by, &[account], keep).await;
    let kept = kept.map_err(|_| MetaError::NotReached)?;
    if kept.is_some_and(|now| now.offers != found.offers) {
        news::changed(shared, &[Part::Offers], None);
    }
    Ok(())
}

/// One field of the account, or nothing when Meta doesn't give it to this business.
async fn field(meta: &Meta<'_>, account: &str, name: &str) -> Result<Option<Value>, MetaError> {
    let with = json!({ "fields": name });
    let mut said = said(meta.ask(Method::GET, account, &with).await)?;
    Ok(said.as_mut().map(|said| said[name].take()))
}

/// Whether Meta can choose the people. Nothing when it only doesn't say so now.
fn can_choose(asked: Result<Value, MetaError>) -> Result<Option<bool>, MetaError> {
    match asked {
        Ok(said) => Ok(Some(said[CHOOSES]["status"] == "ONBOARDED")),
        Err(MetaError::No(no)) => Ok((no.number == NOT_FOR_YOU).then_some(false)),
        Err(error) => Err(error),
    }
}

/// What Meta says, and nothing when it says no.
fn said(asked: Result<Value, MetaError>) -> Result<Option<Value>, MetaError> {
    match asked {
        Ok(said) => Ok(Some(said)),
        Err(MetaError::No(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// How the agreement stands. Meta says who signs it and not when, so the moments are those at
/// which Blank heard of it.
pub(super) fn stands(said: &Value, before: Agreement, now: i64) -> Agreement {
    let text = |name: &str| said[name].as_str().unwrap_or_default().to_string();
    let (name, email) = (text("signer_name"), text("signer_email"));
    match (said["status"].as_str(), before) {
        (Some("accepted"), Agreement::Signed { at, .. }) => Agreement::Signed { name, at },
        (Some("accepted"), _) => Agreement::Signed { name, at: now },
        (
            Some("pending"),
            Agreement::Waiting {
                sent_at, again_at, ..
            },
        ) => Agreement::Waiting {
            name,
            email,
            sent_at,
            again_at,
        },
        (Some("pending"), _) => Agreement::Waiting {
            name,
            email,
            sent_at: now,
            again_at: now + SENT_AGAIN_AFTER,
        },
        (Some("none"), _) => Agreement::None,
        (_, before) => before,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whatsapp::meta::MetaNo;

    #[test]
    fn a_passing_no_says_nothing_about_choosing() {
        let no = |number| {
            Err(MetaError::No(MetaNo {
                number,
                ..MetaNo::default()
            }))
        };
        let said = |status: &str| Ok(json!({ CHOOSES: { "status": status } }));
        assert_eq!(can_choose(said("ONBOARDED")).ok(), Some(Some(true)));
        assert_eq!(can_choose(said("ELIGIBLE")).ok(), Some(Some(false)));
        assert_eq!(can_choose(no(NOT_FOR_YOU)).ok(), Some(Some(false)));
        assert_eq!(can_choose(no(2)).ok(), Some(None));
    }

    #[test]
    fn an_agreement_keeps_its_moments() {
        let said = |status: &str| json!({ "status": status, "signer_name": "Nora", "signer_email": "nora@example.com" });
        let waiting = stands(&said("pending"), Agreement::None, 100);
        let Agreement::Waiting { again_at, .. } = &waiting else {
            panic!("nobody has to sign");
        };
        assert_eq!(*again_at, 400);
        assert!(stands(&said("pending"), waiting.clone(), 900) == waiting);
        let signed = stands(&said("accepted"), waiting, 1_000);
        assert!(stands(&said("accepted"), signed.clone(), 2_000) == signed);
        assert!(stands(&Value::Null, signed.clone(), 3_000) == signed);
        assert!(stands(&said("none"), signed, 3_000) == Agreement::None);
    }
}
