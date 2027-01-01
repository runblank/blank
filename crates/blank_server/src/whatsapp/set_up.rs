//! Setting a number up once its key is here: Meta gets this machine's own address, the number
//! is registered when it is used only in Blank, it stands in the workspace, and its phone is
//! asked for contacts and old chats.

use std::{path::Path, sync::Arc, time::Duration};

use blank_db::{Database, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{NumberAtMeta, PersonStep, just_connected};
use rand::RngExt;
use reqwest::Method;
use serde_json::json;

use super::{
    account_news::look_again,
    ask_person, key, look,
    meta::{Meta, MetaError},
    news,
    service::ServiceError,
    templates,
};
use crate::shared::{Shared, unix_secs};

/// Meta's number for a PIN that isn't the one the number already has.
const OTHER_PIN: i64 = 133005;

/// Meta's number for contacts or old chats that were asked for before.
const ASKED_BEFORE: i64 = 2593108;

/// What Meta calls the contacts and the old chats of a phone.
const CONTACTS: &str = "smb_app_state_sync";
const OLD_CHATS: &str = "history";

/// How long after connecting Meta still takes the question for them, in seconds.
pub(super) const ASKED_WITHIN: i64 = 24 * 60 * 60;

/// How soon Meta is asked for them again when it gave no answer, at first and at the longest.
const BETWEEN: Duration = Duration::from_secs(15);
const LONGEST_BETWEEN: Duration = Duration::from_secs(10 * 60);

/// What somebody chose before the browser opened.
pub(super) struct Chosen {
    pub(super) on_phone: bool,
    /// The number that connects again, or moves into Blank only.
    pub(super) number: Option<WhatsAppNumber>,
    /// Works as the person.
    pub(super) db: Database,
}

/// Lets Meta reach this machine and gives the address, or nothing when this server has no
/// door for Meta.
pub(super) async fn open_door(shared: &Shared) -> Result<Option<String>, ServiceError> {
    let whatsapp = &shared.whatsapp;
    let (Some(service), Some((port, path))) = (whatsapp.service.get(), whatsapp.door.get()) else {
        return Ok(None);
    };
    service.open_door(*port, path).await.map(Some)
}

/// Sets up the number somebody has just connected, and gives its name and phone number. Why
/// it couldn't is for the log, so it holds nothing of the business.
pub(super) async fn set_up(
    shared: &Arc<Shared>,
    chosen: &Chosen,
    account: &str,
    token: String,
) -> Result<(String, String), &'static str> {
    let _alone = shared.whatsapp.alone.lock().await;
    let folder = shared.folder().ok_or("there is no folder for the key")?;
    key::change(folder, account, |key| key.token = token)
        .map_err(|_| "the key could not be kept")?;
    let numbers = chosen.db.whatsapp_numbers(WhatsAppBy::Blank);
    let numbers = numbers.await.map_err(|_| "the numbers could not be read")?;
    let of_account = |number: &WhatsAppNumber| number.account_id.as_deref() == Some(account);
    let first = !numbers.iter().any(of_account);
    let done = number(shared, folder, chosen, account, numbers).await;
    // A key that no number needs isn't kept.
    if done.is_err() && first && key::forget(folder, account).is_err() {
        tracing::warn!("the key of a WhatsApp account could not be removed");
    }
    done
}

async fn number(
    shared: &Arc<Shared>,
    folder: &Path,
    chosen: &Chosen,
    account: &str,
    known: Vec<WhatsAppNumber>,
) -> Result<(String, String), &'static str> {
    let meta = Meta::of(shared, account).map_err(|_| "Meta can't be asked")?;
    let at_meta = look::account(&meta, account).await;
    let at_meta = at_meta.map_err(|_| "Meta did not describe the account")?;
    let numbers = look::numbers(&meta, account).await;
    let numbers = numbers.map_err(|_| "Meta did not list the numbers")?;
    let working: Vec<String> = known
        .iter()
        .filter(|number| number.state != "disconnected")
        .filter_map(|number| number.meta_id.clone())
        .collect();
    let wanted = chosen.number.as_ref().map(|number| number.phone.as_str());
    let found = just_connected(&numbers, &working, wanted, chosen.on_phone)
        .ok_or("the account has no number")?;
    let address = open_door(shared).await.map_err(|_| "there is no address")?;
    subscribe(folder, &meta, account, address.as_deref())
        .await
        .map_err(|_| "Meta did not take the address")?;
    if !found.on_phone {
        register(folder, &meta, account, &found.id)
            .await
            .map_err(|_| "Meta did not register the number")?;
    }
    look::keep_account(&chosen.db, &at_meta)
        .await
        .map_err(|_| "the account could not be kept")?;
    let same = known
        .iter()
        .find(|number| number.meta_id.as_deref() == Some(&found.id))
        .or_else(|| known.iter().find(|number| found.has_phone(&number.phone)));
    let kept = match same {
        Some(number) => again(chosen, &number.name, found, account).await,
        None => add(chosen, &known, found, account).await,
    };
    let kept = kept.map_err(|_| "the number could not be kept")?;
    templates::copy::connected(shared);
    if kept.on_phone {
        tokio::spawn(from_the_phone(shared.clone(), kept.clone(), false));
    }
    tokio::spawn(look_at_all(shared.clone(), account.to_string()));
    let steps: &[PersonStep] = match (&chosen.number, kept.on_phone) {
        (None, _) => &[PersonStep::ConnectNumber],
        (Some(_), true) => &[PersonStep::ConnectAgain],
        (Some(_), false) => &[PersonStep::ConnectAgain, PersonStep::MoveNumber],
    };
    ask_person::done(shared, &chosen.db, steps, &kept.name).await;
    Ok((kept.name, kept.phone))
}

/// Looks at every number of an account whose key has just come. With it, the others that were
/// connected before work again as well.
async fn look_at_all(shared: Arc<Shared>, account: String) {
    let _alone = shared.whatsapp.alone.lock().await;
    let Some(db) = shared.database() else {
        return;
    };
    if let Err(error) = look_again(&shared, &db, &account, None).await {
        shared
            .whatsapp
            .missed("an account was not looked at", &error);
    }
    news::changed(&shared, &[Part::Standing, Part::Number], None);
}

/// Tells Meta where the chats of this account go, and keeps what it was told.
pub(super) async fn subscribe(
    folder: &Path,
    meta: &Meta<'_>,
    account: &str,
    address: Option<&str>,
) -> Result<(), MetaError> {
    let with = match address {
        // The address holds the secret, so this word only has to be there.
        Some(address) => json!({ "override_callback_uri": address, "verify_token": "blank" }),
        None => json!({}),
    };
    let path = format!("{account}/subscribed_apps");
    meta.ask(Method::POST, &path, &with).await?;
    let told = key::change(folder, account, |key| {
        key.address = address.map(str::to_string);
    });
    if told.is_err() {
        tracing::warn!("what Meta was told of this machine could not be kept");
    }
    Ok(())
}

/// Registers a number that is used only in Blank. Meta wants six digits for that, and later
/// the same ones again.
pub(super) async fn register(
    folder: &Path,
    meta: &Meta<'_>,
    account: &str,
    number: &str,
) -> Result<(), MetaError> {
    let known = key::read(folder, account).and_then(|key| key.pins.get(number).cloned());
    let pin = known.unwrap_or_else(|| format!("{:06}", rand::rng().random_range(0..1_000_000)));
    key::change(folder, account, |key| {
        key.pins.insert(number.to_string(), pin.clone());
    })
    .map_err(|_| MetaError::NoKey)?;
    let path = format!("{number}/register");
    let with = json!({ "messaging_product": "whatsapp", "pin": pin });
    match meta.ask(Method::POST, &path, &with).await {
        Err(MetaError::No(no)) if no.number == OTHER_PIN => {
            // The number had one before. Whoever has the key may replace it.
            meta.ask(Method::POST, number, &json!({ "pin": pin }))
                .await?;
            meta.ask(Method::POST, &path, &with).await?;
        }
        other => drop(other?),
    }
    if key::read(folder, account).is_some_and(|key| key.out.contains(number)) {
        let back = key::change(folder, account, |key| {
            key.out.remove(number);
        });
        if back.is_err() {
            tracing::warn!("a number stays noted as taken out at Meta");
        }
    }
    Ok(())
}

/// Adds a number nobody had here, under the name customers see until the team gives it one.
async fn add(
    chosen: &Chosen,
    known: &[WhatsAppNumber],
    found: &NumberAtMeta,
    account: &str,
) -> anyhow::Result<WhatsAppNumber> {
    let first = match found.name.trim() {
        "" => found.phone.as_str(),
        name => name,
    };
    let taken = |name: &str| known.iter().any(|number| number.name == name);
    let mut name = first.to_string();
    let mut count = 2;
    while taken(&name) {
        name = format!("{first} {count}");
        count += 1;
    }
    let mut row = WhatsAppNumber {
        name,
        ..WhatsAppNumber::default()
    };
    look::fill(&mut row, found);
    works_again(&mut row, account);
    chosen.db.add_whatsapp_row(WhatsAppBy::Person, row).await
}

/// Takes a number into use again that was here before. Its name and its chats stay.
async fn again(
    chosen: &Chosen,
    name: &str,
    found: &NumberAtMeta,
    account: &str,
) -> anyhow::Result<WhatsAppNumber> {
    let (found, account) = (found.clone(), account.to_string());
    let changed =
        chosen
            .db
            .change_whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Person, &[name], move |row| {
                look::fill(row, &found);
                works_again(row, &account);
            });
    changed
        .await?
        .ok_or_else(|| anyhow::anyhow!("the number is no longer here"))
}

fn works_again(row: &mut WhatsAppNumber, account: &str) {
    row.account_id = Some(account.to_string());
    row.state = "working".to_string();
    row.state_at = unix_secs() as i64;
    row.stopped_why = None;
    // The old chats are on their way until Meta says otherwise.
    row.history_percent = row.on_phone.then_some(0);
}

/// Asks a number's phone for its contacts and then for its old chats. Meta takes each of them
/// once, and only on the first day, so until then it is asked until it answers. `asked` says
/// that Blank may have asked already, so what Meta was asked for before is still on its way.
pub(super) async fn from_the_phone(shared: Arc<Shared>, number: WhatsAppNumber, asked: bool) {
    let (Some(account), Some(id)) = (&number.account_id, &number.meta_id) else {
        return;
    };
    let path = format!("{id}/smb_app_data");
    let mut open = vec![(CONTACTS, asked), (OLD_CHATS, asked)];
    let mut pause = BETWEEN;
    loop {
        let too_late = unix_secs() as i64 >= number.state_at + ASKED_WITHIN;
        let mut left = Vec::new();
        for (what, asked) in open {
            let with = json!({ "messaging_product": "whatsapp", "sync_type": what });
            let answer = match Meta::of(&shared, account) {
                Ok(meta) => meta.ask(Method::POST, &path, &with).await,
                Err(error) => Err(error),
            };
            let coming = match answer {
                Ok(_) => true,
                Err(error) if error.is_for_now() && !too_late => {
                    left.push((what, asked || error == MetaError::NoAnswer));
                    continue;
                }
                Err(MetaError::No(no)) => asked && no.sub == Some(ASKED_BEFORE),
                Err(_) => false,
            };
            if what == OLD_CHATS
                && !coming
                && let Err(error) = look::no_old_chats(&shared, id).await
            {
                let reason = format!("{error:#}");
                tracing::warn!(reason, "a WhatsApp number could not be changed");
            }
        }
        if left.is_empty() {
            return;
        }
        open = left;
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LONGEST_BETWEEN);
        if !connected_as_before(&shared, &number).await {
            return;
        }
    }
}

/// Whether nobody connected this number anew or took it out of use since. Meta can have locked
/// or stopped it meanwhile, which ends again.
async fn connected_as_before(shared: &Shared, before: &WhatsAppNumber) -> bool {
    let (Some(db), Some(id)) = (shared.database(), &before.meta_id) else {
        return false;
    };
    let number = db.whatsapp_row_of_meta::<WhatsAppNumber>(WhatsAppBy::Blank, id);
    number.await.ok().flatten().is_some_and(|now| {
        now.state_at == before.state_at || matches!(&*now.state, "locked" | "stopped")
    })
}
