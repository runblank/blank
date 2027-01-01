//! Watches the list with the products, also while nobody has Blank open.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use blank_db::{Database, WhatsAppAccount};
use blank_protocol::whatsapp::Part;
use tokio::sync::Notify;

use super::setup::{self, Setup};
use crate::{shared::Shared, whatsapp::news};

/// How long a change waits for others that come with it, and the longest time between two looks.
const GATHER: Duration = Duration::from_secs(3);
const LOOKS_AT_LEAST: Duration = Duration::from_secs(6 * 60 * 60);

/// When to try again after something went wrong, at first and at the longest.
const AFTER_TROUBLE: Duration = Duration::from_secs(30);
const AFTER_MUCH_TROUBLE: Duration = Duration::from_secs(30 * 60);

/// What the server keeps of the catalog while it runs.
#[derive(Default)]
pub(crate) struct Keeping {
    woken: Notify,
    /// Only one at a time changes the catalog.
    alone: tokio::sync::Mutex<()>,
}

impl Keeping {
    /// Something changed in the workspace, which can be a product.
    pub(crate) fn wake(&self) {
        self.woken.notify_one();
    }
}

/// What is known from one look to the next.
struct Known {
    /// How the list stood at the last look, and when that was.
    list: Option<(String, Instant)>,
    /// How long Meta is left alone after trouble.
    trouble: Option<Duration>,
}

/// Keeps the catalog as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let mut known = Known {
        list: None,
        trouble: None,
    };
    let keeping = &shared.whatsapp.catalog;
    loop {
        // While the business moves, nothing goes out from here.
        let Some(db) = shared.database().filter(|_| !shared.is_moving()) else {
            tokio::select! {
                changed = watch.changed() => if changed.is_err() {
                    return;
                },
                () = tokio::time::sleep(AFTER_TROUBLE) => {}
            }
            continue;
        };
        let round = round(&shared, &db, &mut known).await;
        let wait = round.unwrap_or_else(|error| {
            tracing::info!(reason = %format!("{error:#}"), "the catalog was not kept");
            let wait = known.trouble.map_or(AFTER_TROUBLE, |wait| wait * 2);
            known.trouble = Some(wait.min(AFTER_MUCH_TROUBLE));
            wait.min(AFTER_MUCH_TROUBLE)
        });
        let until = Instant::now() + wait;
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(until.into()) => break,
                () = keeping.woken.notified() => {}
            }
            // Trouble isn't over sooner because something changed here.
            if known.trouble.is_none() {
                tokio::time::sleep(GATHER).await;
                break;
            }
        }
    }
}

/// Looks at the list once, and gives when to look again.
async fn round(shared: &Arc<Shared>, db: &Database, known: &mut Known) -> anyhow::Result<Duration> {
    let keeping = &shared.whatsapp.catalog;
    let _alone = keeping.alone.lock().await;
    let Some((account, setup)) = setup::read(db).await? else {
        return Ok(LOOKS_AT_LEAST);
    };
    if setup.list.is_some() {
        take_over(shared, db, known, &account, &setup).await?;
    }
    known.trouble = None;
    Ok(LOOKS_AT_LEAST)
}

/// Sees whether the owner's list is different since the last time. Gives whether the list can be
/// read.
async fn take_over(
    shared: &Arc<Shared>,
    db: &Database,
    known: &mut Known,
    account: &WhatsAppAccount,
    setup: &Setup,
) -> anyhow::Result<bool> {
    let found = setup::list_of(db, setup).await?;
    let (Some((list, columns)), Some(currency)) = (found, &account.currency) else {
        return Ok(false);
    };
    let Some(stands) = db.whatsapp_products_stand(&list.id).await? else {
        return Ok(false);
    };
    let stands = format!("{stands} {} {columns:?} {currency}", list.id);
    let same =
        |(before, at): &(String, Instant)| *before == stands && at.elapsed() < LOOKS_AT_LEAST;
    if known.list.as_ref().is_some_and(same) {
        return Ok(true);
    }
    news::changed(shared, &[Part::Catalog], None);
    known.list = Some((stands, Instant::now()));
    Ok(true)
}
