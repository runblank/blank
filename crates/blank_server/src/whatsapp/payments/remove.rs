//! Taking a payment account away. New orders can't be paid that way any more. What was paid
//! stays as it is, and Meta can't be asked about the rest once the account is gone.

use std::time::Duration;

use blank_db::{WhatsAppBy, WhatsAppPaymentAccount};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    BY_UPI, Refusal, RemovePaymentAccount, RemovedAccount,
    refusals::{none_named, one_of},
};
use reqwest::Method;
use serde_json::json;

use super::{accounts::at_meta, look, set_up::ACCOUNT};
use crate::whatsapp::{
    functions::{Answer, Came, Step, Work, broke, not_allowed},
    may,
    meta::{Meta, MetaError},
    news,
};

/// How long the last look at the orders that still wait may take.
const LAST_LOOK: Duration = Duration::from_secs(20);

pub(in crate::whatsapp) async fn remove_payment_account(
    work: &Work,
    with: RemovePaymentAccount,
    step: Step,
) -> Answer<RemovePaymentAccount> {
    let all = work.db.whatsapp_payment_accounts(WhatsAppBy::Person).await;
    let all = all.map_err(broke)?;
    let Some((row, waiting)) = all.iter().find(|(row, _)| row.name == with.account) else {
        return Err(vec![match all.is_empty() {
            true => none_named("account", "payment account"),
            false => one_of("account", all.iter().map(|(row, _)| &row.name)),
        }]);
    };
    may::remove::<WhatsAppPaymentAccount>(&work.db, vec![vec![row.name.clone()]]).await?;
    let removed = RemovedAccount {
        waiting: u64::try_from(*waiting).unwrap_or_default(),
    };
    if step == Step::Check {
        let would = json!({ "account": row.name, "waiting": removed.waiting });
        return Ok((Came::Would(would), Vec::new()));
    }

    if row.through != BY_UPI && removed.waiting > 0 {
        last_look(work, &row.name).await;
    }
    let accounts = &work.shared.whatsapp.payment_accounts;
    let _turn = accounts.turn.lock().await;
    at_meta_too(work, &row.name).await?;
    let (by, key) = (WhatsAppBy::Person, [row.name.as_str()]);
    let gone = work
        .db
        .remove_whatsapp_row::<WhatsAppPaymentAccount>(by, &key);
    if !gone.await.map_err(broke)? {
        return Err(not_allowed());
    }
    news::changed(&work.shared, &[Part::Payments, Part::Messages], None);
    Ok((Came::Done(removed), Vec::new()))
}

/// Asks Meta about the orders that wait to be paid there. One can be paid already, with Meta's
/// news of it lost.
async fn last_look(work: &Work, account: &str) {
    let Some(db) = work.shared.database() else {
        return;
    };
    let looks = async {
        db.whatsapp_payments_through_due(account).await?;
        look::round(&work.shared, &db).await
    };
    match tokio::time::timeout(LAST_LOOK, looks).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => {
            tracing::warn!(reason = %error.root_cause(), "the last look at payments failed");
        }
        Err(_) => tracing::info!("the last look at payments took too long"),
    }
}

/// Takes it away at Meta. One that Meta doesn't have any more is as it should be.
async fn at_meta_too(work: &Work, name: &str) -> Result<(), Vec<Refusal>> {
    let account = work.db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.map_err(broke)?;
    let no = |why: MetaError| vec![why.refusal()];
    let account = account.ok_or_else(|| no(MetaError::NoKey))?;
    let meta = Meta::of(&work.shared, &account.id).map_err(no)?;
    let path = format!("{}/{ACCOUNT}", account.id);
    let with = json!({ "configuration_name": name });
    let Err(why) = meta.ask(Method::DELETE, &path, &with).await else {
        return Ok(());
    };
    match at_meta(&work.shared, &account.id).await {
        Ok(all) if !all.iter().any(|one| one.name == name) => Ok(()),
        _ => Err(no(why)),
    }
}
