//! Blank's copy of the ways a business takes payments. Somebody signs in to a payment company
//! outside of Blank, so they are read again when somebody opens them or asks for a payment that
//! none can take, and whenever Meta tells something about one.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, AtomicI64, Ordering},
};

use anyhow::Context;
use blank_db::{Database, WhatsAppBy, WhatsAppPaymentAccount};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{AccountStands, PAYMENT_TERMS, PaymentAccountAtMeta, payment_terms_at};
use reqwest::Method;
use serde_json::Value;

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        meta::{Meta, MetaError, MetaNo},
        news,
        templates::copy::why,
    },
};

/// How long a copy is good enough while Meta tells what changes, in seconds, and while somebody
/// is on a page of Meta's or of a payment company to get one going.
const FRESH: i64 = 5 * 60;
const FRESH_MEANWHILE: i64 = 5;

/// What is known of them besides the rows.
#[derive(Default)]
pub(in crate::whatsapp) struct Accounts {
    /// When they were last read.
    looked: AtomicI64,
    terms: Mutex<Terms>,
    /// One of them can't take payments yet.
    pub(super) waits: AtomicBool,
    /// Only one at a time changes them, so that an old answer of Meta's takes nothing back.
    pub(super) turn: tokio::sync::Mutex<()>,
}

/// Meta's terms for payments, which somebody accepts at Meta.
#[derive(Clone, Default, PartialEq, Eq)]
enum Terms {
    /// Meta never asked for them.
    #[default]
    Fine,
    /// Meta wants them accepted first. It says where, as a rule.
    Wanted(Option<String>),
}

impl Accounts {
    fn terms(&self) -> Terms {
        let terms = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
        terms.clone()
    }

    /// Whether the terms are accepted, and otherwise where somebody does that.
    pub(in crate::whatsapp) fn terms_accepted(&self) -> (bool, Option<String>) {
        match self.terms() {
            Terms::Fine => (true, None),
            Terms::Wanted(address) => (false, address),
        }
    }

    /// Keeps what Meta's answer says about the terms. Gives whether that is different now.
    pub(super) fn hear(&self, no: Option<&MetaNo>) -> bool {
        let now = match no {
            Some(no) if no.number == PAYMENT_TERMS => {
                let address = payment_terms_at(&no.detail);
                Terms::Wanted(address.or_else(|| payment_terms_at(&no.words)))
            }
            Some(_) => return false,
            None => Terms::Fine,
        };
        let mut terms = self.terms.lock().unwrap_or_else(PoisonError::into_inner);
        let before = std::mem::replace(&mut *terms, now);
        before != *terms
    }
}

/// Somebody looks at them. They are read again unless that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    let accounts = &shared.whatsapp.payment_accounts;
    let (last, now) = (&accounts.looked, unix_secs() as i64);
    let before = last.load(Ordering::Relaxed);
    let waits = accounts.waits.load(Ordering::Relaxed) || accounts.terms() != Terms::Fine;
    let fresh = if waits { FRESH_MEANWHILE } else { FRESH };
    // Two windows that open at once ask once.
    let first = || last.compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed);
    if now < before + fresh || first().is_err() {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        if let Err(error) = copy(&shared).await {
            tracing::info!(reason = %format!("{error:#}"), "the payment accounts were not copied");
        }
    });
}

/// Reads all of them, and keeps what is different.
pub(in crate::whatsapp) async fn copy(shared: &Arc<Shared>) -> anyhow::Result<()> {
    let db = shared.database().context("the workspace is not open")?;
    let Some(account) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(());
    };
    let accounts = &shared.whatsapp.payment_accounts;
    let _turn = accounts.turn.lock().await;
    let (found, mut changed) = match at_meta(shared, &account.id).await {
        Ok(found) => (Some(found), accounts.hear(None)),
        Err(MetaError::No(no)) if no.number == PAYMENT_TERMS => (None, accounts.hear(Some(&no))),
        // Without the key nobody can ask, now or later.
        Err(MetaError::NoKey) => return Ok(()),
        Err(error) => return Err(why(error)),
    };
    if let Some(found) = found {
        let waits = found.iter().any(|one| one.stands != AccountStands::Active);
        accounts.waits.store(waits, Ordering::Relaxed);
        changed |= take_in(&db, found).await?;
    }
    accounts.looked.store(unix_secs() as i64, Ordering::Relaxed);
    if changed {
        news::changed(shared, &[Part::Payments], None);
    }
    Ok(())
}

/// All that Meta has for an account.
pub(super) async fn at_meta(
    shared: &Shared,
    account: &str,
) -> Result<Vec<PaymentAccountAtMeta>, MetaError> {
    let path = format!("{account}/payment_configurations");
    let meta = Meta::of(shared, account)?;
    let said = meta.ask(Method::GET, &path, &Value::Null).await?;
    PaymentAccountAtMeta::all(&said).ok_or(MetaError::NoAnswer)
}

/// Makes the rows what Meta has. Gives whether something is different now.
async fn take_in(db: &Database, found: Vec<PaymentAccountAtMeta>) -> anyhow::Result<bool> {
    let by = WhatsAppBy::Blank;
    let known = db.whatsapp_payment_accounts(by).await?;
    let mut changed = false;
    for (row, _) in &known {
        if !found.iter().any(|account| account.name == row.name) {
            changed |= db
                .remove_whatsapp_row::<WhatsAppPaymentAccount>(by, &[&row.name])
                .await?;
        }
    }
    for account in found {
        let before = known.iter().find(|(row, _)| row.name == account.name);
        let now = row(account);
        match before {
            None => {
                db.add_whatsapp_row(by, now).await?;
                changed = true;
            }
            Some((before, _)) => {
                let same = WhatsAppPaymentAccount {
                    changed_at: now.changed_at,
                    ..before.clone()
                };
                if same != now {
                    let name = now.name.clone();
                    db.change_whatsapp_row(by, &[&name], move |row| *row = now)
                        .await?;
                    changed = true;
                }
            }
        }
    }
    Ok(changed)
}

/// One of them as it is kept.
pub(super) fn row(account: PaymentAccountAtMeta) -> WhatsAppPaymentAccount {
    WhatsAppPaymentAccount {
        name: account.name,
        through: account.through,
        address: account.upi_id,
        state: account.stands.name().to_string(),
        sells_code: account.merchant_code,
        purpose_code: account.purpose_code,
        changed_at: unix_secs() as i64,
    }
}
