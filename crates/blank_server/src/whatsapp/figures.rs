//! Copies what Meta counted once a day, so that it stays here when Meta has forgotten it. Days
//! that were missed come with the next copy, as far back as Meta still has them.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::Context;
use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppCounted, WhatsAppDays};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Clock, digits};

use super::{
    meta::{Meta, MetaError},
    news,
    templates::copy::why,
};
use crate::shared::{Shared, unix_secs};

mod ask;

use ask::Asking;

const DAY: i64 = 24 * 60 * 60;

/// How far back Meta can be asked, and how many days come once more because they can still
/// change.
const BACK: i64 = 364 * DAY;
const AGAIN: i64 = 4 * DAY;

/// How long after a copy that failed the next one waits.
const LATER: i64 = 10 * 60;

/// How the copying goes.
#[derive(Default)]
pub(super) struct Copying {
    runs: AtomicBool,
    last: Mutex<Last>,
}

/// The day on which all was last copied, and when it was last tried.
#[derive(Default)]
struct Last {
    day: String,
    tried: i64,
}

/// Copies what is missing, unless that was done today.
pub(super) fn opened(shared: &Arc<Shared>) {
    let Some(db) = shared.database() else {
        return;
    };
    let copying = &shared.whatsapp.figures;
    let now = unix_secs() as i64;
    let today = Clock::of(Some(db.time_zone())).day(now);
    {
        let mut last = copying.last.lock().unwrap_or_else(PoisonError::into_inner);
        let waits = last.day == today || now < last.tried + LATER;
        if waits || copying.runs.swap(true, Ordering::AcqRel) {
            return;
        }
        last.tried = now;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        let copied = all(&shared, &db, now).await;
        let copying = &shared.whatsapp.figures;
        match copied {
            Ok(()) => {
                let mut last = copying.last.lock().unwrap_or_else(PoisonError::into_inner);
                last.day = today;
            }
            Err(error) => {
                tracing::info!(reason = %format!("{error:#}"), "Meta's figures were not copied");
            }
        }
        copying.runs.store(false, Ordering::Release);
    });
}

/// The numbers of each account, by how Meta writes them.
type Accounts = BTreeMap<String, BTreeMap<String, String>>;

/// Copies everything that can be had. Gives the first thing that went wrong.
async fn all(shared: &Arc<Shared>, db: &Database, now: i64) -> anyhow::Result<()> {
    let mut accounts = Accounts::new();
    for number in db.whatsapp_numbers(WhatsAppBy::Blank).await? {
        if let Some(account) = number.account_id {
            let numbers = accounts.entry(account).or_default();
            numbers.insert(digits(&number.phone), number.name);
        }
    }
    let counted = db.whatsapp_counted().await?;
    let mut went_well = Ok(());
    for (account, numbers) in &accounts {
        if let Err(error) = of_account(shared, db, (account, numbers), &counted, now).await {
            went_well = went_well.and(Err(error));
        }
    }
    went_well
}

async fn of_account(
    shared: &Arc<Shared>,
    db: &Database,
    (account, numbers): (&str, &BTreeMap<String, String>),
    counted: &[WhatsAppCounted],
    now: i64,
) -> anyhow::Result<()> {
    let row = db.whatsapp_row::<WhatsAppAccount>(WhatsAppBy::Blank, &[account]);
    let row = row.await?;
    let asking = Asking {
        meta: Meta::of(shared, account).map_err(why)?,
        account,
        currency: row.and_then(|account| account.currency),
        numbers,
    };
    let since = |last: fn(&WhatsAppCounted) -> Option<&String>| {
        let of = counted
            .iter()
            .filter(|one| numbers.values().any(|name| *name == one.number));
        // One that Meta never counted is asked for from as far back as Meta goes.
        let days = of.map(|one| last(one).and_then(|day| Clock::of(Some("UTC")).read(day)));
        let first = now - BACK;
        let last = days.min().flatten().unwrap_or(first);
        ((last - AGAIN).max(first), now)
    };
    let costs = asking.costs(since(|one| one.costs.as_ref())).await;
    let countries = costs.as_deref().map(ask::by_volume).unwrap_or_default();
    let calls = asking.calls(since(|one| one.calls.as_ref())).await;
    let span = since(|one| one.messages.as_ref());
    let messages = asking.messages(span, &countries).await;
    let none = WhatsAppDays::default;
    let came = [
        ("costs", costs.map(|costs| WhatsAppDays { costs, ..none() })),
        ("calls", calls),
        (
            "messages",
            messages.map(|messages| WhatsAppDays { messages, ..none() }),
        ),
    ];
    let mut went_well = Ok(());
    for (what, came) in came {
        let kept = match came {
            Ok(days) => db.whatsapp_days_came(days).await,
            Err(error) => Err(why(error)),
        };
        // One of them can be closed to Blank while the others are not.
        went_well = went_well.and(kept.with_context(|| format!("copy the {what}")));
    }
    news::changed(shared, &[Part::Insights], None);
    went_well
}
