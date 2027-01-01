//! Whether Meta gets its money from the business: what it has to charge, and what it
//! couldn't charge. Meta says so only by not sending a message, and never how much of the
//! money that was added is left.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::Duration,
};

use blank_db::{Database, WhatsAppAccount, WhatsAppBy};
use blank_protocol::whatsapp::{Part, Problem};
use blank_whatsapp::{Clock, Money, PersonStep};
use reqwest::Method;
use serde_json::json;

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{ask_person, look, meta::Meta, news},
};

/// Added money below this soon runs out, in the smallest unit of its currency.
const LOW: i64 = 100 * 100;

/// A business in this country has to pay Meta in this currency from January 1, 2027.
const PAYS_IN: (&str, &str, i64) = ("IN", "INR", 1_798_761_600);

/// How Blank looks whether Meta gets its money again, and how long it takes what Meta said
/// before for true.
const LOOK_EVERY: Duration = Duration::from_secs(60);
const HOLDS: i64 = 5 * 60;

/// Many messages can fail at once, and then Meta is asked about the account only once.
const ONCE_IN: i64 = 60;

/// Looking after an account that doesn't pay.
#[derive(Default)]
pub(in crate::whatsapp) struct Watching {
    runs: AtomicBool,
    /// When Meta was last asked because it refused a message.
    asked: AtomicI64,
}

/// What is wrong with how this account pays.
pub(in crate::whatsapp) fn problems(
    account: &WhatsAppAccount,
    clock: &Clock,
    now: i64,
) -> Vec<Problem> {
    let mut found = Vec::new();
    // Meta gives the free replies anew each month.
    let this_month = |at: &i64| clock.month(*at) == clock.month(now);
    if account.no_card_at.filter(this_month).is_some() {
        found.push(Problem::NoCard);
    }
    if let Some(at) = account.card_failed_at {
        found.push(Problem::CardFailed { at });
    }
    let currency = account.currency.as_deref();
    match account.money_left {
        Some(left) if account.pays_by.as_deref() == Some("money added") => {
            if left <= 0 {
                found.push(Problem::MoneyUsedUp);
            } else if left < LOW {
                let currency = currency.unwrap_or_default().to_string();
                let left = Money {
                    amount: left,
                    currency,
                };
                found.push(Problem::MoneyLow { left });
            }
        }
        _ => {}
    }
    let (country, needs, from) = PAYS_IN;
    if let Some(now) = currency.filter(|now| *now != needs)
        && account.country.as_deref() == Some(country)
    {
        found.push(Problem::Currency {
            now: now.to_string(),
            needs: needs.to_string(),
            from,
        });
    }
    found
}

/// Meta didn't send a message because it isn't paid. Why, the account tells. `free` says that
/// the message was one of those that cost nothing until the free ones of a month are used up.
pub(in crate::whatsapp) async fn refused(shared: &Arc<Shared>, free: bool) {
    let now = unix_secs() as i64;
    let asked = &shared.whatsapp.paying.asked;
    let before = asked.load(Ordering::Relaxed);
    let first = || asked.compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed);
    if before > now - ONCE_IN || first().is_err() {
        return;
    }
    let Some(db) = shared.database() else {
        return;
    };
    let Ok(Some(account)) = db.whatsapp_account(WhatsAppBy::Blank).await else {
        return;
    };
    let Some(stands) = ask(shared, &account.id).await else {
        return;
    };
    let change = move |row: &mut WhatsAppAccount| {
        if !stands.has_card {
            if free {
                row.no_card_at = Some(now);
                row.card_failed_at = None;
            }
        } else if !stands.not_paid && pays_ahead(row) {
            row.pays_by = Some("money added".to_string());
            row.money_left = Some(0);
            row.money_at = Some(now);
        } else {
            row.card_failed_at = row.card_failed_at.or(Some(now));
        }
    };
    keep(&db, &account.id, change).await;
    news::changed(shared, &[Part::Standing], None);
    watch(shared);
}

/// Only businesses in India can add money ahead. Meta has something to charge then and finds
/// nothing wrong with it, and still isn't paid.
fn pays_ahead(account: &WhatsAppAccount) -> bool {
    let (country, currency, _) = PAYS_IN;
    account.country.as_deref() == Some(country) && account.currency.as_deref() == Some(currency)
}

/// What Meta says about paying.
#[derive(Clone, Copy)]
struct Stands {
    has_card: bool,
    not_paid: bool,
}

async fn ask(shared: &Shared, account: &str) -> Option<Stands> {
    let meta = Meta::of(shared, account).ok()?;
    let with = json!({ "fields": "primary_funding_id" });
    let said = meta.ask(Method::GET, account, &with).await.ok()?;
    let at_meta = look::account(&meta, account).await.ok()?;
    Some(Stands {
        has_card: !said["primary_funding_id"].is_null(),
        not_paid: at_meta.not_paid,
    })
}

async fn keep(
    db: &Database,
    account: &str,
    change: impl FnOnce(&mut WhatsAppAccount) + Send + 'static,
) {
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[account], change);
    if let Err(error) = kept.await {
        tracing::warn!(reason = %format!("{error:#}"), "how an account pays was not kept");
    }
}

/// Whether something Meta said about paying still stands.
fn is_open(account: &WhatsAppAccount) -> bool {
    let used_up = account.money_at.is_some() && account.money_left == Some(0);
    account.no_card_at.is_some() || account.card_failed_at.is_some() || used_up
}

/// Looks from time to time whether Meta gets its money again, for as long as it doesn't.
pub(in crate::whatsapp) fn watch(shared: &Arc<Shared>) {
    if shared.whatsapp.paying.runs.swap(true, Ordering::AcqRel) {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        while look_again(&shared).await {
            tokio::time::sleep(LOOK_EVERY).await;
        }
        shared.whatsapp.paying.runs.store(false, Ordering::Release);
    });
}

/// Gives whether something still stands.
async fn look_again(shared: &Arc<Shared>) -> bool {
    let Some(db) = shared.database() else {
        return false;
    };
    let Ok(Some(account)) = db.whatsapp_account(WhatsAppBy::Blank).await else {
        return false;
    };
    if !is_open(&account) {
        return false;
    }
    let now = unix_secs() as i64;
    let Some(stands) = ask(shared, &account.id).await else {
        return true;
    };
    let mut row = account.clone();
    settle(&mut row, stands, now);
    if row == account {
        return true;
    }
    let still = is_open(&row);
    keep(&db, &account.id, move |row| settle(row, stands, now)).await;
    if !still {
        let steps = [PersonStep::AddCard, PersonStep::AddMoney];
        for number in db
            .whatsapp_numbers(WhatsAppBy::Blank)
            .await
            .iter()
            .flatten()
        {
            ask_person::done(shared, &db, &steps, &number.name).await;
        }
        shared.whatsapp.campaigns.wake();
    }
    news::changed(shared, &[Part::Standing], None);
    still
}

/// Takes out what is over. Nobody can ask how much money was added, so what was used up is
/// tried again after a while.
fn settle(account: &mut WhatsAppAccount, stands: Stands, now: i64) {
    let old = |at: Option<i64>| at.is_some_and(|at| at < now - HOLDS);
    if stands.has_card {
        account.no_card_at = None;
    }
    if stands.has_card && !stands.not_paid && old(account.card_failed_at) {
        account.card_failed_at = None;
    }
    if old(account.money_at) && account.money_left == Some(0) {
        account.money_left = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_not_paid_is_over_once_meta_says_so() {
        let mut account = WhatsAppAccount {
            no_card_at: Some(1_000),
            card_failed_at: Some(1_000),
            money_left: Some(0),
            money_at: Some(1_000),
            ..WhatsAppAccount::default()
        };
        let stands = |has_card, not_paid| Stands { has_card, not_paid };
        settle(&mut account, stands(false, true), 1_060);
        assert!(account.no_card_at.is_some() && account.money_left.is_some());
        settle(&mut account, stands(true, true), 1_000 + 2 * HOLDS);
        assert!(account.no_card_at.is_none() && account.money_left.is_none());
        assert!(is_open(&account));
        settle(&mut account, stands(true, false), 1_000 + 2 * HOLDS);
        assert!(!is_open(&account));
    }
}
