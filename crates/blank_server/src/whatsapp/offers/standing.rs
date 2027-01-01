//! How the business stands with Meta's service for offers, as its settings show it.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use anyhow::Context;
use blank_db::{Database, WhatsAppBy};
use blank_protocol::{
    Failure,
    whatsapp::{Agreement, Offers, Part},
};
use blank_whatsapp::PersonStep;

use super::{AGREEMENT, META_CHOOSES, WEBSITE, kept, look, shares_taps, usual};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        ask_person,
        look::{account, keep_account},
        meta::{Meta, MetaError},
        news,
        reading::failed,
    },
};

/// How long what Meta said is good enough, in seconds.
const FRESH: i64 = 60;

/// What the settings of offers show.
pub(in crate::whatsapp) async fn offers(db: &Database) -> Result<Offers, Failure> {
    let account = db.whatsapp_account(WhatsAppBy::Person);
    let account = account.await.map_err(failed)?.unwrap_or_default();
    Ok(Offers {
        terms_accepted_at: account.offer_terms_at,
        changes: usual(&account),
        shares_taps: shares_taps(&account),
        website: kept(&account, WEBSITE),
        agreement: kept(&account, AGREEMENT).unwrap_or_default(),
        meta_chooses: kept(&account, META_CHOOSES).unwrap_or_default(),
    })
}

/// The same once Meta was asked. When Meta isn't reached, it is what Blank knew before.
pub(in crate::whatsapp) async fn look_now(
    shared: &Arc<Shared>,
    db: &Database,
) -> Result<Offers, Failure> {
    if let Err(error) = ask(shared).await {
        tracing::info!(reason = %format!("{error:#}"), "the settings of offers were not read");
    }
    let offers = offers(db).await?;
    let signed = matches!(offers.agreement, Agreement::Signed { .. });
    let done = [
        (
            offers.terms_accepted_at.is_some(),
            PersonStep::AcceptOfferTerms,
        ),
        (signed, PersonStep::SignPriceAgreement),
    ];
    for (_, step) in done.into_iter().filter(|(done, _)| *done) {
        ask_person::done(shared, db, &[step], "").await;
    }
    Ok(offers)
}

/// When Blank last asked Meta what is set for offers.
#[derive(Default)]
pub(in crate::whatsapp) struct Looked(AtomicI64);

/// Somebody looks at the settings. Meta says nothing when somebody signs or changes one there,
/// so it is asked again unless that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    let (last, now) = (&shared.whatsapp.offers.0, unix_secs() as i64);
    let before = last.load(Ordering::Relaxed);
    // Two windows that open at once ask once.
    let first = || last.compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed);
    if now < before + FRESH || first().is_err() {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        if let Err(error) = ask(&shared).await {
            tracing::info!(reason = %format!("{error:#}"), "the settings of offers were not read");
        }
    });
}

/// Asks Meta for the terms and for everything that is set.
async fn ask(shared: &Arc<Shared>) -> anyhow::Result<()> {
    let _alone = shared.whatsapp.alone.lock().await;
    let db = shared.database().context("the workspace is not open")?;
    let Some(row) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(());
    };
    let no = |_: MetaError| anyhow::anyhow!("Meta did not say how the account stands");
    let meta = Meta::of(shared, &row.id).map_err(no)?;
    let at_meta = account(&meta, &row.id).await.map_err(no)?;
    keep_account(&db, &at_meta).await?;
    if at_meta.offer_terms != row.offer_terms_at.is_some() {
        news::changed(shared, &[Part::Offers, Part::Standing], None);
    }
    look(shared, &db, &meta, &row.id).await.map_err(no)
}
