//! Keeping what is connected in order: at each start Meta gets this machine's address when it
//! has a new one, and from time to time Blank looks how the accounts stand.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy};
use blank_protocol::whatsapp::Part;

use super::{
    account_news::look_again,
    key,
    meta::{Meta, MetaError},
    news,
    service::Service,
    set_up,
};
use crate::shared::{Shared, unix_secs};

/// How often Blank looks how the accounts stand when Meta tells nothing.
const LOOK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// When it tries again after the service or Meta was out of reach.
const SOON: Duration = Duration::from_secs(60);

/// How long after connecting Meta still takes the question for contacts and old chats.
const ASKED_WITHIN: i64 = 24 * 60 * 60;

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
    loop {
        let went_well = look(&shared, &db).await;
        let wait = if went_well {
            next_look(&db).await
        } else {
            SOON
        };
        tokio::time::sleep(wait).await;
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
            tokio::spawn(set_up::from_the_phone(shared.clone(), number));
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
        if let Err(error) = look_again(shared, db, &account, None).await {
            tracing::info!(reason = %format!("{error:#}"), "an account was not looked at");
            went_well = false;
        }
    }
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
