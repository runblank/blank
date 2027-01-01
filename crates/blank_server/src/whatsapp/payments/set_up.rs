//! Setting up a way to take payments. A UPI ID takes them at once. For a payment company Meta
//! gives the address of a page where somebody signs in there, and Blank sees none of it.

use std::sync::{Arc, atomic::Ordering};

use blank_db::{Database, WhatsAppBy, WhatsAppPaymentAccount};
use blank_protocol::{
    Failure,
    whatsapp::{DoneOr, NewPaymentAccount, Part, PaymentSignIn},
};
use blank_whatsapp::{
    AccountStands, BY_UPI, PAYMENT_TERMS, PaymentAccountAtMeta, Refusal, is_payment_company,
    payment_companies,
    refusals::{
        one_of,
        selling::{accept_payment_terms, no_account},
    },
    rules::accounts::{NewAccount, check_account},
    stops,
};
use reqwest::{Method, Url};
use serde_json::{Value, json};

use super::accounts::row;
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        may,
        meta::{Meta, MetaError},
        news,
        reading::failed,
    },
};

/// Where a payment account is added and removed, and where a new page to sign in on is given.
pub(super) const ACCOUNT: &str = "payment_configuration";
const SIGN_IN: &str = "generate_payment_configuration_oauth_link";

type SignIn = Result<PaymentSignIn, Vec<Refusal>>;

/// Adds one.
pub(in crate::whatsapp) async fn add(
    shared: &Arc<Shared>,
    db: &Database,
    asked: NewPaymentAccount,
) -> Result<DoneOr, Failure> {
    let may = db.whatsapp_allows("whatsapp.payment_accounts", "INSERT");
    if !may.await.map_err(failed)? {
        return Ok(answer(Err(vec![Refusal::new(blank_db::NOT_ALLOWED)])));
    }
    let _turn = shared.whatsapp.payment_accounts.turn.lock().await;
    let known = db.whatsapp_payment_accounts(WhatsAppBy::Person).await;
    let known = known.map_err(failed)?;
    let by_upi = asked.service == BY_UPI;
    let name = asked.name.trim();
    let same = |row: &WhatsAppPaymentAccount| row.name.to_lowercase() == name.to_lowercase();
    let wanted = NewAccount {
        name,
        upi_id: by_upi.then_some(asked.upi_id.as_str()),
        merchant_code: asked.merchant_code.trim(),
        purpose_code: asked.purpose_code.trim(),
    };
    let mut wrong = check_account(&wanted, known.iter().any(|(row, _)| same(row)));
    if !by_upi && !is_payment_company(&asked.service) {
        wrong.push(one_of("service", payment_companies().chain(["UPI ID"])));
    }
    if stops(&wrong) {
        return Ok(answer(Err(wrong)));
    }
    let new = PaymentAccountAtMeta {
        name: name.to_string(),
        through: asked.service,
        upi_id: by_upi.then(|| asked.upi_id.trim().to_string()),
        stands: match by_upi {
            true => AccountStands::Active,
            false => AccountStands::NeedsConnecting,
        },
        merchant_code: Some(asked.merchant_code.trim().to_string()),
        purpose_code: Some(asked.purpose_code.trim().to_string()),
    };
    if let Err(refused) = may::add(db, row(new.clone())).await {
        return Ok(answer(Err(refused)));
    }
    let signs_in = match ask(shared, db, ACCOUNT, &new.to_add())
        .await
        .map_err(failed)?
    {
        Ok(signs_in) => signs_in,
        Err(refused) => return Ok(answer(Err(refused))),
    };
    let added = db.add_whatsapp_row(WhatsAppBy::Person, row(new)).await;
    added.map_err(failed)?;
    news::changed(shared, &[Part::Payments], None);
    Ok(answer(Ok(signs_in)))
}

/// Gives a new page to sign in on, for one that was added and never connected, or isn't any
/// more.
pub(in crate::whatsapp) async fn connect(
    shared: &Arc<Shared>,
    db: &Database,
    name: &str,
) -> Result<DoneOr, Failure> {
    let may = db.whatsapp_allows("whatsapp.payment_accounts", "UPDATE");
    if !may.await.map_err(failed)? {
        return Ok(answer(Err(vec![Refusal::new(blank_db::NOT_ALLOWED)])));
    }
    let row = db.whatsapp_row::<WhatsAppPaymentAccount>(WhatsAppBy::Person, &[name]);
    let row = row.await.map_err(failed)?;
    if row.is_none_or(|row| row.through == BY_UPI) {
        return Ok(answer(Err(vec![no_account()])));
    }
    let now = unix_secs() as i64;
    let keep = move |row: &mut WhatsAppPaymentAccount| row.changed_at = now;
    if let Err(refused) = may::change(db, &[name], keep).await {
        return Ok(answer(Err(refused)));
    }
    let with = json!({ "configuration_name": name });
    let signs_in = ask(shared, db, SIGN_IN, &with).await.map_err(failed)?;
    Ok(answer(signs_in))
}

/// Asks Meta for it, and gives the page that somebody signs in on.
async fn ask(
    shared: &Arc<Shared>,
    db: &Database,
    what: &str,
    with: &Value,
) -> anyhow::Result<SignIn> {
    let accounts = &shared.whatsapp.payment_accounts;
    let Some(account) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(Err(vec![MetaError::NoKey.refusal()]));
    };
    let path = format!("{}/{what}", account.id);
    let said = match Meta::of(shared, &account.id) {
        Ok(meta) => meta.ask(Method::POST, &path, with).await,
        Err(why) => Err(why),
    };
    Ok(match said {
        Ok(said) => {
            let address = said["oauth_url"].as_str().and_then(page);
            accounts.hear(None);
            accounts
                .waits
                .fetch_or(address.is_some(), Ordering::Relaxed);
            Ok(PaymentSignIn { address })
        }
        Err(MetaError::No(no)) if no.number == PAYMENT_TERMS => {
            accounts.hear(Some(&no));
            news::changed(shared, &[Part::Payments], None);
            Err(vec![accept_payment_terms()])
        }
        Err(why) => Err(vec![why.refusal()]),
    })
}

/// An address that a browser may open. Plain `http` is only for a stand-in on this computer.
fn page(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let here = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    (url.scheme() == "https" || url.scheme() == "http" && here).then(|| url.to_string())
}

fn answer(came: SignIn) -> DoneOr {
    match came {
        Ok(signs_in) => DoneOr {
            done: Some(json!(signs_in)),
            ..DoneOr::default()
        },
        Err(refused) => DoneOr {
            refused,
            ..DoneOr::default()
        },
    }
}
