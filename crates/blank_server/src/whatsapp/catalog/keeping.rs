//! Keeps the catalog at Meta the same as the owner's list, also while nobody has Blank open.
//! What waits stands in the tables, so a restart goes on where it stopped.

use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppNumber, WhatsAppProductAtMeta};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{catalog::Shop, digits};
use tokio::sync::Notify;

use super::{
    at_meta, from_meta, list, parts, pictures,
    setup::{self, Setup},
};
use crate::{
    shared::Shared,
    whatsapp::{
        meta::{Meta, MetaError},
        news,
        templates::copy::why,
    },
};

/// How long a change waits for others that come with it, and the longest time between two looks.
const GATHER: Duration = Duration::from_secs(3);
const LOOKS_AT_LEAST: Duration = Duration::from_secs(6 * 60 * 60);

/// When Meta is asked what it says about the products, after it was given some: soon, and then
/// less and less often as long as it checks any.
const FIRST_ASKED: Duration = Duration::from_secs(10);
const ASKED_AT_LEAST: Duration = Duration::from_secs(60 * 60);

/// When to try again after something went wrong, at first and at the longest.
const AFTER_TROUBLE: Duration = Duration::from_secs(30);
const AFTER_MUCH_TROUBLE: Duration = Duration::from_secs(30 * 60);

/// How long what Meta says is good enough for somebody who opens the catalog.
const FRESH: Duration = Duration::from_secs(60);

/// How many products go in one package. Meta asks for fewer than 3,000.
const PACKAGE: u32 = 1_000;

/// What the server keeps of the catalog while it runs.
#[derive(Default)]
pub(crate) struct Keeping {
    woken: Notify,
    /// Meta is asked how the products stand, whenever that was done last.
    ask: AtomicBool,
    /// When Meta last said how they stand.
    asked: Mutex<Option<Instant>>,
    /// Only one at a time changes the catalog.
    pub(super) alone: tokio::sync::Mutex<()>,
}

impl Keeping {
    /// Something changed in the workspace, which can be a product.
    pub(crate) fn wake(&self) {
        self.woken.notify_one();
    }

    /// Asks Meta soon how the products stand.
    pub(super) fn ask_soon(&self) {
        self.ask.store(true, Ordering::Relaxed);
        self.wake();
    }

    fn was_asked(&self) -> Option<Instant> {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn asked_now(&self) {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }
}

/// Somebody looks at the catalog. Meta is asked how the products stand unless it was just now.
pub(in crate::whatsapp) fn opened(shared: &Shared) {
    let keeping = &shared.whatsapp.catalog;
    if keeping.was_asked().is_none_or(|at| at.elapsed() >= FRESH) {
        keeping.ask_soon();
    }
}

/// What is known from one look to the next.
struct Known {
    /// How the list stood when its products were last taken over, and when that was.
    list: Option<(String, Instant)>,
    /// When to ask Meta about the products, and how long after that again.
    ask_at: Instant,
    ask_after: Duration,
    /// How long Meta is left alone after trouble.
    trouble: Option<Duration>,
}

/// Keeps the catalog as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let mut known = Known {
        list: None,
        ask_at: Instant::now(),
        ask_after: Duration::ZERO,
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
            // Trouble isn't over sooner because something changed here, but perhaps when
            // somebody looks.
            if known.trouble.is_none() || keeping.ask.load(Ordering::Relaxed) {
                tokio::time::sleep(GATHER).await;
                break;
            }
        }
    }
}

/// Brings Meta's catalog up to the list once, and gives when to look again.
async fn round(shared: &Arc<Shared>, db: &Database, known: &mut Known) -> anyhow::Result<Duration> {
    let keeping = &shared.whatsapp.catalog;
    let _alone = keeping.alone.lock().await;
    let Some((account, setup)) = setup::read(db).await? else {
        return Ok(LOOKS_AT_LEAST);
    };
    let meta = match Meta::of(shared, &account.id) {
        Ok(meta) => meta,
        // Nobody can tell Meta anything, so what is here stays as it was.
        Err(MetaError::NoKey) => return Ok(LOOKS_AT_LEAST),
        Err(error) => return Err(why(error)),
    };
    let asked = keeping.ask.swap(false, Ordering::Relaxed);
    if asked {
        // Somebody looks at the catalog or has set it up, and a picture can have come since.
        known.list = None;
    }
    if setup.list.is_some()
        && take_over(shared, db, known, &account, &setup).await?
        && give(shared, db, &meta, &account, &setup).await?
    {
        known.ask_after = FIRST_ASKED;
        known.ask_at = Instant::now() + FIRST_ASKED;
    }
    if asked || known.ask_at <= Instant::now() {
        let checks = ask(shared, db, &meta, &account.id).await?;
        known.ask_after = match checks {
            true => (known.ask_after * 2).clamp(FIRST_ASKED, ASKED_AT_LEAST),
            false => LOOKS_AT_LEAST,
        };
        known.ask_at = Instant::now() + known.ask_after;
    }
    known.trouble = None;
    Ok(known.ask_at.saturating_duration_since(Instant::now()))
}

/// Takes over what is different in the owner's list since the last time. Gives whether what is
/// here is as the list has it. Meta keeps what it has while the list can't be read.
async fn take_over(
    shared: &Arc<Shared>,
    db: &Database,
    known: &mut Known,
    account: &WhatsAppAccount,
    setup: &Setup,
) -> anyhow::Result<bool> {
    let found = setup::list_of(db, setup).await?;
    let shop = shop(db, account).await?;
    let (Some((list, columns)), Some(shop), Some(currency)) = (found, shop, &account.currency)
    else {
        return Ok(false);
    };
    let Some(stands) = db.whatsapp_products_stand(&list.id).await? else {
        return Ok(false);
    };
    let stands = format!("{stands} {} {columns:?} {currency} {shop:?}", list.id);
    let same =
        |(before, at): &(String, Instant)| *before == stands && at.elapsed() < LOOKS_AT_LEAST;
    if known.list.as_ref().is_some_and(same) {
        return Ok(true);
    }
    let Some(products) = list::products(db, &list.id, columns, currency).await? else {
        return Ok(false);
    };
    let kept = db.whatsapp_in_catalog().await?;
    let (changed, gone) = list::changes(shared, products.rows, kept, &shop).await;
    if !changed.is_empty() || !gone.is_empty() {
        db.whatsapp_catalog_changed(changed, gone).await?;
        news::changed(shared, &[Part::Catalog], None);
    }
    known.list = Some((stands, Instant::now()));
    Ok(true)
}

/// What customers know the business as, and where they open its catalog. Nothing while it has no
/// number.
pub(super) async fn shop(db: &Database, account: &WhatsAppAccount) -> anyhow::Result<Option<Shop>> {
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await?;
    let shows = numbers.iter().find(|number| number.show_catalog);
    Ok(shows.or(numbers.first()).map(|number| Shop {
        name: match account.business.is_empty() {
            true => number.shown_name.clone().unwrap_or_default(),
            false => account.business.clone(),
        },
        address: catalog_link(&number.phone),
    }))
}

/// The address that opens the catalog in a chat with a number.
fn catalog_link(phone: &str) -> String {
    format!("https://wa.me/c/{}", digits(phone))
}

/// Keeps what customers see of the catalog in a chat with a number.
pub(super) fn shows(number: &mut WhatsAppNumber, catalog: bool, cart: bool) {
    number.show_catalog = catalog;
    number.show_cart = cart;
    number.catalog_link = catalog.then(|| catalog_link(&number.phone));
}

/// Hands over everything that is different from what Meta was given. Gives whether there was
/// any.
async fn give(
    shared: &Arc<Shared>,
    db: &Database,
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    setup: &Setup,
) -> anyhow::Result<bool> {
    let mut waits = db.whatsapp_catalog_waits(PACKAGE).await?;
    if waits.is_empty() {
        return Ok(false);
    }
    let pictures = pictures::address(shared, &account.id);
    let pictures = pictures.context("Meta can't fetch pictures from here")?;
    let kept = db.whatsapp_in_catalog().await?.into_iter();
    let codes: HashSet<String> = kept.map(|kept| kept.product.code).collect();
    let catalog = at_meta::catalog(db, meta, account, setup, &codes).await;
    let catalog = catalog.map_err(at_meta::NotReady::why)?;
    if setup.id.is_none() {
        // Another catalog has other products.
        waits = db.whatsapp_catalog_waits(PACKAGE).await?;
    }
    while !waits.is_empty() {
        let given = at_meta::give(meta, &catalog, &waits, &pictures).await;
        let (package, refused) = given.map_err(why)?;
        let waits_for = package.is_some();
        // Meta gives no package when it took none of it.
        db.whatsapp_catalog_given(waits, Some(package.unwrap_or_default()))
            .await?;
        if !waits_for {
            db.whatsapp_catalog_checked("", refused).await?;
        }
        waits = db.whatsapp_catalog_waits(PACKAGE).await?;
    }
    news::changed(shared, &[Part::Catalog], None);
    Ok(true)
}

/// Asks Meta how all products stand. Gives whether it still checks any.
async fn ask(
    shared: &Arc<Shared>,
    db: &Database,
    meta: &Meta<'_>,
    account: &str,
) -> anyhow::Result<bool> {
    // It can have got its catalog just now.
    let setup = setup::read(db).await?.map(|(_, setup)| setup);
    let setup = setup.unwrap_or_default();
    let id = match &setup.id {
        Some(id) => id.clone(),
        None if setup.list.is_some() => return Ok(false),
        None => match parts::connected(meta, account).await.map_err(why)? {
            Some(id) => id,
            None => return Ok(false),
        },
    };
    let mut works = false;
    for package in db.whatsapp_catalog_packages().await? {
        match at_meta::package(meta, &id, &package).await.map_err(why)? {
            Some(refused) => db.whatsapp_catalog_checked(&package, refused).await?,
            None => works = true,
        }
    }
    let products = at_meta::products(meta, &id).await.map_err(why)?;
    let (changed, checks) = match setup.list {
        Some(_) => {
            let seen = products.into_iter().map(|product| WhatsAppProductAtMeta {
                state: product.stands.map(|stands| stands.name().to_string()),
                code: product.code,
                meta_id: product.id,
                why: product.why,
                no_picture: product.no_picture,
            });
            db.whatsapp_catalog_seen(seen.collect()).await?
        }
        None => from_meta::take_over(shared, db, products).await?,
    };
    if changed {
        news::changed(shared, &[Part::Catalog], None);
    }
    shared.whatsapp.catalog.asked_now();
    Ok(works || checks)
}
