//! Keeping what is connected in order: at each start Meta gets this machine's address when it
//! has a new one, and from time to time Blank looks how the accounts stand. And taking a
//! number out of use.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy, WhatsAppNumber};
use blank_protocol::{Failure, Nothing, code, whatsapp::Part};
use blank_whatsapp::PersonStep;
use reqwest::Method;
use serde_json::json;
use tokio::sync::watch;

use super::{
    WhatsApp,
    account::storage,
    account_news::look_again,
    ask_person, figures, key,
    meta::{Meta, MetaError},
    news,
    reading::failed,
    service::Service,
    set_up, templates,
};
use crate::shared::{Shared, unix_secs};

/// How often Blank looks how the accounts stand when Meta tells nothing.
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// When it tries again after the service or Meta was out of reach. When only something of it
/// couldn't be read, it waits longer each time, and at most this long.
const SOON: Duration = Duration::from_secs(60);
const AT_THE_LATEST: Duration = Duration::from_secs(60 * 60);

/// How long after connecting Meta still takes the question for contacts and old chats.
const ASKED_WITHIN: i64 = 24 * 60 * 60;

/// Counts what Blank wanted to read at Meta and couldn't.
pub(super) struct Missed(watch::Sender<u64>);

impl Missed {
    pub(super) fn new() -> Missed {
        Missed(watch::Sender::new(0))
    }
}

impl WhatsApp {
    /// Something at Meta wasn't read: what the log says about it, and why. Meta tells much of it
    /// only to who asks, so Blank looks once more until it was read.
    pub(super) fn missed(&self, what: &str, error: &anyhow::Error) {
        tracing::info!(reason = %format!("{error:#}"), "{what}");
        self.missed.0.send_modify(|count| *count += 1);
    }
}

/// Begins keeping WhatsApp in order on a machine that has a service.
pub(super) fn start(shared: &Arc<Shared>, service: crate::machine::Service) {
    if shared.whatsapp.service.set(Service::new(service)).is_err() {
        return;
    }
    tokio::spawn(keep(shared.clone()));
}

async fn keep(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let db = loop {
        if let Some(db) = shared.database() {
            break db;
        }
        if watch.changed().await.is_err() {
            return;
        }
    };
    resume(&shared, &db).await;
    let mut pause = SOON;
    loop {
        let mut missed = shared.whatsapp.missed.0.subscribe();
        let went_well = look(&shared, &db).await;
        let wait = if went_well {
            next_look(&db).await
        } else {
            SOON
        };
        tokio::select! {
            biased;
            Ok(()) = missed.changed() => {
                tokio::time::sleep(wait.min(pause)).await;
                pause = (pause * 2).min(AT_THE_LATEST);
            }
            () = tokio::time::sleep(wait) => if went_well {
                pause = SOON;
            }
        }
    }
}

/// The accounts that connected numbers are in.
async fn accounts(db: &Database) -> anyhow::Result<BTreeSet<String>> {
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await?;
    Ok(numbers
        .into_iter()
        .filter_map(|number| number.account_id)
        .collect())
}

/// Asks the phones of new numbers again for what they were being asked for when this server
/// stopped. Meta says so when it was asked before.
async fn resume(shared: &Arc<Shared>, db: &Database) {
    let since = unix_secs() as i64 - ASKED_WITHIN;
    let numbers = db.whatsapp_numbers(WhatsAppBy::Blank).await;
    for number in numbers.unwrap_or_default() {
        let new = number.state == "working" && number.state_at > since;
        if new && number.on_phone && number.history_percent == Some(0) {
            tokio::spawn(set_up::from_the_phone(shared.clone(), number, true));
        }
    }
}

/// Looks at every account once. Gives whether all of it worked.
async fn look(shared: &Arc<Shared>, db: &Database) -> bool {
    let accounts = match accounts(db).await {
        Ok(accounts) => accounts,
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "the WhatsApp accounts were not read");
            return false;
        }
    };
    if accounts.is_empty() {
        return true;
    }
    let _alone = shared.whatsapp.alone.lock().await;
    let address = set_up::open_door(shared).await;
    let mut went_well = address.is_ok();
    for account in accounts {
        if let Ok(Some(address)) = &address {
            went_well &= tell_address(shared, &account, address).await;
        }
        went_well &= storage::bring_back(shared, &account).await.is_ok();
        if let Err(error) = look_again(shared, db, &account, None).await {
            tracing::info!(reason = %format!("{error:#}"), "an account was not looked at");
            went_well = false;
        }
    }
    templates::copy::opened(shared);
    figures::opened(shared);
    news::changed(shared, &[Part::Standing, Part::Number], None);
    went_well
}

/// Gives Meta the address of this machine when it was told another one. Gives whether Meta
/// has the right one now, or never will through this key.
async fn tell_address(shared: &Shared, account: &str, address: &str) -> bool {
    let Some(folder) = shared.folder() else {
        return true;
    };
    let told = key::read(folder, account).map(|key| key.address);
    if told.is_none() || told.flatten().as_deref() == Some(address) {
        return true;
    }
    let Ok(meta) = Meta::of(shared, account) else {
        return false;
    };
    let told = set_up::subscribe(folder, &meta, account, Some(address)).await;
    !matches!(told, Err(MetaError::NotReached | MetaError::NoAnswer))
}

/// How long until something Meta holds back is free again, or the next look is due.
async fn next_look(db: &Database) -> Duration {
    let now = unix_secs() as i64;
    let account = db.whatsapp_account(WhatsAppBy::Blank).await;
    let account = account.ok().flatten();
    let ends = account.map(|account| [account.stopped_until, account.templates_stopped_until]);
    let ends = ends.into_iter().flatten().flatten();
    let next = ends.filter(|end| *end > now).min();
    let left = next.and_then(|end| u64::try_from(end - now + 1).ok());
    left.map_or(LOOK_EVERY, |left| Duration::from_secs(left).min(LOOK_EVERY))
}

/// Takes a number out of use in Blank. Its chats stay. One that is also on a phone goes on
/// working there.
pub(super) async fn disconnect(
    shared: &Arc<Shared>,
    db: &Database,
    name: &str,
) -> Result<Nothing, Failure> {
    let _alone = shared.whatsapp.alone.lock().await;
    let not_allowed = || Failure::new(code::FAILED, blank_db::NOT_ALLOWED);
    let found = db.whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Person, &[name]);
    let number = found.await.map_err(failed)?.ok_or_else(not_allowed)?;
    let leaves = |row: &mut WhatsAppNumber| {
        // Without Meta's ids nothing that comes from Meta is about this number any more.
        row.meta_id = None;
        row.account_id = None;
        row.state = "disconnected".to_string();
        row.state_at = unix_secs() as i64;
        row.stopped_until = None;
        row.stopped_why = None;
        row.history_percent = None;
    };
    let may = db.whatsapp_may_change(vec![vec![name.to_string()]], leaves);
    if !may.await.map_err(failed)? {
        return Err(not_allowed());
    }
    if let Some(account) = &number.account_id {
        leave_meta(shared, db, &number, account).await?;
    }
    let changed = db.change_whatsapp_row(WhatsAppBy::Person, &[name], leaves);
    changed.await.map_err(failed)?.ok_or_else(not_allowed)?;
    ask_person::done(shared, db, &[PersonStep::DisconnectNumber], name).await;
    news::changed(shared, &[Part::Standing, Part::Number, Part::Chats], None);
    Ok(Nothing {})
}

/// Ends at Meta what was begun there for a number, and for its account with the last one.
async fn leave_meta(
    shared: &Shared,
    db: &Database,
    number: &WhatsAppNumber,
    account: &str,
) -> Result<(), Failure> {
    let failed = |error: MetaError| match error {
        // What Meta doesn't know any more is over already.
        MetaError::No(_) | MetaError::NoKey => Ok(()),
        error => Err(Failure::new(code::FAILED, error.refusal().why)),
    };
    let others = db.whatsapp_numbers(WhatsAppBy::Blank).await;
    let others = others.map_err(|error| Failure::new(code::FAILED, format!("{error:#}")))?;
    let last = !others
        .iter()
        .any(|other| other.name != number.name && other.account_id.as_deref() == Some(account));
    if let Ok(meta) = Meta::of(shared, account) {
        if let Some(id) = number.meta_id.as_deref().filter(|_| !number.on_phone) {
            let path = format!("{id}/deregister");
            let gone = meta.ask(Method::POST, &path, &json!({})).await;
            gone.map(drop).or_else(failed)?;
        }
        if last {
            let path = format!("{account}/subscribed_apps");
            let gone = meta.ask(Method::DELETE, &path, &json!({})).await;
            gone.map(drop).or_else(failed)?;
        }
    }
    if last {
        if let Some(folder) = shared.folder()
            && key::forget(folder, account).is_err()
        {
            tracing::warn!("the key of a WhatsApp account could not be removed");
        }
        if let Some(service) = shared.whatsapp.service.get()
            && service.forget(account).await.is_err()
        {
            tracing::info!("the service still has an account that is no longer here");
        }
    }
    Ok(())
}
