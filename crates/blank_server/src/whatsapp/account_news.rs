//! What Meta tells about an account and its numbers, and what follows from it here. Most of
//! it only says that something changed, so Meta is asked how things stand now.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{AccountNews, AccountSaid, Held, Stop, Stopped, WhyLeft, digits};

use super::{
    account::{self, blue_tick, without_template},
    calls, catalog, groups, links, look,
    meta::{Meta, MetaError},
    news, offers, profile, set_up, templates,
};
use crate::shared::{Shared, unix_secs};

/// Why Meta holds messages back, in the words of the screens.
const REPORTED: &str = "people reported them";

/// Why Meta holds calls back, in the words of the screens.
const BLOCKED: &str = "people blocked or reported them";

/// A lock Meta doesn't speak of any more is over when it is older than this.
const LOCK_SHOWS: i64 = 60 * 60;

/// How long Meta may take until a number it has just told about can no longer be reached.
const SINKS_IN: [Duration; 2] = [Duration::from_secs(30), Duration::from_secs(300)];

/// What was heard about each account since Blank started.
#[derive(Default)]
pub(super) struct Heard(Mutex<HashMap<String, Held>>);

/// Takes in one thing Meta told about an account. An error means that it has to be taken in
/// again later.
pub(super) async fn hear(shared: &Arc<Shared>, told: AccountNews) -> anyhow::Result<()> {
    let _alone = shared.whatsapp.alone.lock().await;
    let db = open(shared)?;
    let by = WhatsAppBy::Blank;
    let found = db.whatsapp_row::<WhatsAppAccount>(by, &[&told.account]);
    let Some(account) = found.await? else {
        return Ok(());
    };
    match &told.said {
        AccountSaid::Nothing => return Ok(()),
        AccountSaid::Locked | AccountSaid::Unlocked => held(shared, &db, account, &told).await?,
        AccountSaid::Stopped(stops) => {
            held(shared, &db, account, &told).await?;
            calls_stopped(&db, &told.account, stops).await?;
        }
        AccountSaid::BlueTick { number, given } => {
            let (at, given) = (told.at, *given);
            let number = db.whatsapp_row_of_meta::<WhatsAppNumber>(by, number);
            if let Some(number) = number.await? {
                let decided = move |row: &mut WhatsAppNumber| blue_tick::decided(row, given, at);
                db.change_whatsapp_row(by, &[&number.name], decided).await?;
            }
            if given {
                // It can have groups now, and they need a template of Meta's.
                templates::copy::connected(shared);
            }
        }
        AccountSaid::Username { phone } => {
            if let Some(number) = number_with(&db, &told.account, phone).await? {
                account::look::look(shared, &number).await;
            }
        }
        AccountSaid::WithoutTemplate(said) => {
            without_template::heard(&db, &told.account, told.at, *said).await?;
            news::changed(shared, &[Part::Chats], None);
        }
        AccountSaid::OfferTerms => {
            let at = told.at;
            let accepted =
                db.change_whatsapp_row::<WhatsAppAccount>(by, &[&account.id], move |row| {
                    row.offer_terms_at = row.offer_terms_at.or(Some(at));
                });
            accepted.await?;
        }
        AccountSaid::CallsSet { number } => {
            let number = db.whatsapp_row_of_meta::<WhatsAppNumber>(by, number);
            if let Some(number) = number.await? {
                calls::look(shared, &number).await;
            }
            return Ok(());
        }
        AccountSaid::VoicemailForced { phone } => {
            voicemail_forced(shared, &db, &told, phone).await?;
        }
        AccountSaid::NameDecided { phone, approved } => {
            name_decided(shared, &db, &told.account, phone, *approved).await?;
        }
        AccountSaid::Changed => {
            look_again(shared, &db, &told.account, None).await?;
        }
        AccountSaid::Disconnected(why) => {
            let left = Left {
                at: told.at,
                why: *why,
            };
            if !look_again(shared, &db, &told.account, Some(left)).await? {
                tokio::spawn(look_later(shared.clone(), told.account.clone(), left));
            }
        }
    }
    news::changed(shared, &[Part::Standing, Part::Number], None);
    Ok(())
}

fn open(shared: &Shared) -> anyhow::Result<Database> {
    shared
        .database()
        .ok_or_else(|| anyhow::anyhow!("the workspace is not open"))
}

/// When Meta told that numbers stopped working here, and what it said about why.
#[derive(Clone, Copy)]
pub(super) struct Left {
    at: i64,
    why: WhyLeft,
}

/// Takes in that Meta holds something back, or no longer does.
async fn held(
    shared: &Shared,
    db: &Database,
    account: WhatsAppAccount,
    told: &AccountNews,
) -> anyhow::Result<()> {
    let now_held = {
        let heard = &shared.whatsapp.heard.0;
        let mut heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
        let held = heard.entry(told.account.clone()).or_default();
        held.locked_at = account.locked_at;
        held.templates_until = account.templates_stopped_until;
        held.messages_until = account.stopped_until;
        held.hear(told.at, &told.said);
        held.clone()
    };
    let by = WhatsAppBy::Blank;
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[&told.account], move |row| {
        let had = (
            row.locked_at,
            row.templates_stopped_until,
            row.stopped_until,
        );
        let has = (
            now_held.locked_at,
            now_held.templates_until,
            now_held.messages_until,
        );
        if had != has {
            // What was asked before was about something else.
            row.review_asked_at = None;
        }
        row.locked_at = now_held.locked_at;
        row.templates_stopped_until = now_held.templates_until;
        row.stopped_until = now_held.messages_until;
        let why = |until: Option<i64>| until.map(|_| REPORTED.to_string());
        row.templates_stopped_why = why(now_held.templates_until);
        row.stopped_why = why(now_held.messages_until);
    });
    if let Some(account) = changed.await? {
        settle(db, &account).await?;
    }
    Ok(())
}

/// Brings the numbers of an account in line with what Meta holds back from it.
async fn settle(db: &Database, account: &WhatsAppAccount) -> anyhow::Result<()> {
    let by = WhatsAppBy::Blank;
    for number in db.whatsapp_numbers(by).await? {
        if number.account_id.as_deref() != Some(&account.id) || number.state == "disconnected" {
            continue;
        }
        let account = account.clone();
        let changed = db.change_whatsapp_row::<WhatsAppNumber>(by, &[&number.name], move |row| {
            stands(row, &account, unix_secs() as i64);
        });
        changed.await?;
    }
    Ok(())
}

/// How a number stands that Meta still reaches Blank for.
fn stands(row: &mut WhatsAppNumber, account: &WhatsAppAccount, now: i64) {
    let stopped = account.stopped_until.filter(|until| *until > now);
    let (state, since) = match (account.locked_at, stopped) {
        (Some(at), _) => ("locked", at),
        (None, Some(_)) => ("stopped", now),
        (None, None) => ("working", now),
    };
    if row.state != state {
        row.state = state.to_string();
        row.state_at = since;
    }
    row.stopped_until = stopped;
    row.stopped_why = stopped.and(account.stopped_why.clone());
}

/// Keeps until when Meta holds back the calls of a number.
async fn calls_stopped(db: &Database, account: &str, stops: &[Stop]) -> anyhow::Result<()> {
    for stop in stops {
        let (phone, by_us) = match &stop.what {
            Stopped::Calls { phone } => (phone, true),
            Stopped::CallsIn { phone } => (phone, false),
            Stopped::Templates | Stopped::Messages => continue,
        };
        if let Some(number) = number_with(db, account, phone).await? {
            let until = stop.until;
            let by = WhatsAppBy::Blank;
            let changed =
                db.change_whatsapp_row::<WhatsAppNumber>(by, &[&number.name], move |row| {
                    if by_us {
                        row.calls_stopped_until = row.calls_stopped_until.max(Some(until));
                        row.calls_stopped_why = Some(BLOCKED.to_string());
                    } else {
                        row.calls_in_stopped_until = row.calls_in_stopped_until.max(Some(until));
                    }
                });
            changed.await?;
        }
    }
    Ok(())
}

/// Meta turned on the voicemail of a number by itself. How it is set, Meta has to be asked.
async fn voicemail_forced(
    shared: &Arc<Shared>,
    db: &Database,
    told: &AccountNews,
    phone: &str,
) -> anyhow::Result<()> {
    let Some(number) = number_with(db, &told.account, phone).await? else {
        return Ok(());
    };
    let (by, at) = (WhatsAppBy::Blank, told.at);
    let changed = db.change_whatsapp_row::<WhatsAppNumber>(by, &[&number.name], move |row| {
        row.voicemail_forced_at = Some(at);
    });
    if let Some(row) = changed.await? {
        calls::look(shared, &row).await;
    }
    Ok(())
}

/// The number of an account with this phone number, which stands as digits only.
async fn number_with(
    db: &Database,
    account: &str,
    phone: &str,
) -> anyhow::Result<Option<WhatsAppNumber>> {
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await?;
    Ok(numbers.into_iter().find(|number| {
        number.account_id.as_deref() == Some(account) && digits(&number.phone) == phone
    }))
}

/// Meta decided about a new name for customers. They see it only once the number is
/// registered again.
async fn name_decided(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
    phone: &str,
    approved: bool,
) -> anyhow::Result<()> {
    let Some(number) = number_with(db, account, phone).await? else {
        return Ok(());
    };
    if approved && !number.on_phone && number.state != "disconnected" {
        let folder = shared
            .folder()
            .ok_or_else(|| anyhow::anyhow!("there is no folder for the key"))?;
        let id = number.meta_id.clone().unwrap_or_default();
        match Meta::of(shared, account) {
            Ok(meta) => match set_up::register(folder, &meta, account, &id).await {
                Ok(()) | Err(MetaError::No(_)) => {}
                Err(_) => anyhow::bail!("Meta was not reached to register a number again"),
            },
            Err(_) => return Ok(()),
        }
    }
    look_again(shared, db, account, None).await?;
    Ok(())
}

/// Asks Meta how the account and each of its numbers stand, and keeps it. Gives whether any
/// number isn't reached any more.
pub(super) async fn look_again(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
    left: Option<Left>,
) -> anyhow::Result<bool> {
    let later = |_: MetaError| anyhow::anyhow!("Meta did not say how an account stands");
    let meta = match Meta::of(shared, account) {
        Ok(meta) => Some(meta),
        Err(MetaError::NoKey) => None,
        Err(error) => return Err(later(error)),
    };
    let at_meta = match &meta {
        Some(meta) => look::reached(look::account(meta, account).await).map_err(later)?,
        None => None,
    };
    if let Some(at_meta) = &at_meta {
        look::keep_account(db, at_meta).await?;
        if let Some(meta) = &meta {
            offers::look(shared, db, meta, account)
                .await
                .map_err(later)?;
        }
    }
    let by = WhatsAppBy::Blank;
    let now = unix_secs() as i64;
    let can_send = at_meta.as_ref().is_some_and(|at_meta| at_meta.can_send);
    let kept = db.change_whatsapp_row::<WhatsAppAccount>(by, &[account], move |row| {
        // The news that a lock is over can get lost.
        if can_send && row.locked_at.is_some_and(|at| at < now - LOCK_SHOWS) {
            row.locked_at = None;
            row.review_asked_at = None;
        }
    });
    let Some(kept) = kept.await? else {
        return Ok(false);
    };
    let mut any_left = false;
    for number in db.whatsapp_numbers(by).await? {
        if number.account_id.as_deref() != Some(account) {
            continue;
        }
        let found = match (&meta, &at_meta, &number.meta_id) {
            (Some(meta), Some(_), Some(id)) => look::number(meta, id).await.map_err(later)?,
            _ => None,
        };
        let found = found.filter(|found| found.works);
        any_left |= found.is_none();
        let kept = kept.clone();
        let changed =
            db.change_whatsapp_row::<WhatsAppNumber>(by, &[&number.name], move |row| match found {
                Some(found) => {
                    look::fill(row, &found);
                    stands(row, &kept, now);
                }
                None => no_longer_reached(row, left, now),
            });
        let Some(row) = changed.await?.filter(|row| row.state != "disconnected") else {
            continue;
        };
        account::look::look(shared, &row).await;
        links::new_chat::look(shared, &row).await;
        calls::look(shared, &row).await;
        groups::look(shared, &row).await;
        catalog::look(shared, &row).await;
        // The profile of a number on a phone stays on the phone.
        if !row.on_phone {
            profile::look(shared.clone(), row).await;
        }
    }
    Ok(any_left)
}

/// Keeps that a number no longer works here, since when, and why when Meta told it.
fn no_longer_reached(row: &mut WhatsAppNumber, left: Option<Left>, now: i64) {
    if row.state != "disconnected" {
        row.state = "disconnected".to_string();
        row.state_at = left.map_or(now, |left| left.at.min(now));
        row.stopped_until = None;
        row.stopped_why = None;
        row.history_percent = None;
    }
    let why = left.filter(|_| row.on_phone);
    if let Some(words) = why.and_then(|left| left.why.words()) {
        row.stopped_why = Some(words.to_string());
    }
}

/// Meta told that a number stopped working, and for a moment it still did.
async fn look_later(shared: Arc<Shared>, account: String, left: Left) {
    for wait in SINKS_IN {
        tokio::time::sleep(wait).await;
        let _alone = shared.whatsapp.alone.lock().await;
        let Some(db) = shared.database() else {
            return;
        };
        match look_again(&shared, &db, &account, Some(left)).await {
            Ok(false) => {}
            Ok(true) => {
                news::changed(&shared, &[Part::Standing, Part::Number], None);
                return;
            }
            Err(error) => {
                tracing::info!(reason = %format!("{error:#}"), "an account was not looked at");
            }
        }
    }
}
