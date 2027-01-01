//! Blank's copy of all templates at Meta. It is read in parts when a number connects, until that
//! worked, and again when somebody opens the templates, and Meta's news keeps it current in
//! between.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::Context;
use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{Chooses, OfferChanges, TemplateAtMeta};
use reqwest::Method;
use serde_json::{Value, json};

use super::{group_link, meta_groups, row, told};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        flows,
        meta::{Meta, MetaError},
        news, offers,
    },
};

/// How many templates are read at once.
const AT_ONCE: u32 = 200;

/// The most parts that are read, which is more than Meta lets anybody have.
const MOST_PARTS: usize = 100;

/// How long a copy is good enough while Meta tells what changes, and how soon a try that
/// failed is made again, in seconds.
const FRESH: i64 = 5 * 60;
const AGAIN: i64 = 5;

/// How often the first copy is tried in a row, and how long lies between.
const TRIES: u32 = 10;
const BETWEEN: Duration = Duration::from_secs(30);

/// How the names of the templates begin that Meta makes of messages written without one.
const MADE: &str = "auto_generated_";

/// Meta's subcode for something that isn't there.
const NOT_THERE: i64 = 33;

/// How the copying goes.
#[derive(Default)]
pub(in crate::whatsapp) struct Copying {
    runs: AtomicBool,
    /// When the last try ended, and whether it went well.
    last: Mutex<Option<(i64, bool)>>,
}

impl Copying {
    fn is_due(&self) -> bool {
        let last = *self.last.lock().unwrap_or_else(PoisonError::into_inner);
        last.is_none_or(|(at, well)| {
            let wait = if well { FRESH } else { AGAIN };
            now() >= at + wait
        })
    }
}

fn now() -> i64 {
    unix_secs() as i64
}

/// Somebody looks at the templates. They are read again unless that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    if shared.whatsapp.copying.is_due() {
        begin(shared, 1);
    }
}

/// A number has connected, or the server has started.
pub(in crate::whatsapp) fn connected(shared: &Arc<Shared>) {
    begin(shared, TRIES);
}

fn begin(shared: &Arc<Shared>, tries: u32) {
    if shared.whatsapp.copying.runs.swap(true, Ordering::AcqRel) {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        let mut missed = None;
        for time in 0..tries {
            if time > 0 {
                tokio::time::sleep(BETWEEN).await;
            }
            let out_before = shared.whatsapp.meta.out_since(Some(0)).is_some();
            let copied = all(&shared).await;
            let copying = &shared.whatsapp.copying;
            *copying.last.lock().unwrap_or_else(PoisonError::into_inner) =
                Some((now(), copied.is_ok()));
            let out = shared.whatsapp.meta.out_since(Some(0)).is_some();
            if out != out_before {
                news::changed(&shared, &[Part::Standing], None);
            }
            missed = copied.err();
            match &missed {
                None => break,
                Some(error) => {
                    tracing::info!(reason = %format!("{error:#}"), "the templates were not copied");
                }
            }
        }
        shared.whatsapp.copying.runs.store(false, Ordering::Release);
        if let Some(error) = missed {
            shared
                .whatsapp
                .missed("the templates are looked at once more", &error);
        }
    });
}

/// Reads every template of the account once.
async fn all(shared: &Arc<Shared>) -> anyhow::Result<()> {
    let db = shared.database().context("the workspace is not open")?;
    let by = WhatsAppBy::Blank;
    let Some(account) = db.whatsapp_account(by).await? else {
        return Ok(());
    };
    let first = account.templates_copied_at.is_none();
    if first {
        // What Meta may change in every offer tells what was chosen for a single one.
        let meta = Meta::of(shared, &account.id).map_err(why)?;
        offers::look(shared, &db, &meta, &account.id)
            .await
            .map_err(why)?;
        // The buttons of templates name the flows they open.
        flows::copy::all(shared).await?;
    }
    let copied = parts(shared, &db, &account.id, first).await;
    let most = copied.as_ref().ok().copied();
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[&account.id], move |row| {
        row.templates_copying = None;
        if let Some(most) = most {
            row.templates_copied_at = Some(now());
            row.templates_most = most.or(row.templates_most);
        }
    });
    changed.await?;
    if first {
        news::changed(shared, &[Part::Standing, Part::Templates], None);
    }
    copied?;
    if meta_groups::copy(shared, &db, &account.id).await? {
        news::changed(shared, &[Part::Templates], None);
    }
    if let Err(error) = group_link::have(shared, &db, &account.id).await {
        let reason = format!("{error:#}");
        tracing::info!(
            reason,
            "the template with the link to a group was not sent in"
        );
    }
    Ok(())
}

/// Reads the list part by part and gives how many templates the account can have.
async fn parts(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
    first: bool,
) -> anyhow::Result<Option<i32>> {
    let meta = Meta::of(shared, account).map_err(why)?;
    let (began, beside) = (now(), Beside::read(db).await?);
    let known = db.whatsapp_template_ids().await?;
    let path = format!("{account}/message_templates");
    let mut with = json!({
        "fields": TemplateAtMeta::FIELDS,
        "limit": AT_ONCE,
        "summary": "total_count,message_template_limit",
    });
    let (mut seen, mut most, mut whole) = (HashSet::new(), None, false);
    for _ in 0..MOST_PARTS {
        if first {
            let so_far = i32::try_from(seen.len()).unwrap_or(i32::MAX);
            copying(shared, db, account, so_far).await?;
        }
        let asked_at = now();
        let said = meta.ask(Method::GET, &path, &with).await.map_err(why)?;
        let part = said["data"].as_array().context("Meta gave no list")?;
        let limit = said["summary"]["message_template_limit"].as_i64();
        most = most.or(limit.and_then(|most| i32::try_from(most).ok()));
        seen.extend(part.iter().filter_map(still_there));
        let changed = take_in(shared, db, part, &beside, asked_at).await?;
        if changed > 0 {
            news::changed(shared, &[Part::Templates], None);
        }
        if said["paging"]["next"].is_null() {
            whole = true;
            break;
        }
        with["after"] = said["paging"]["cursors"]["after"].clone();
    }
    // Only a whole list says what is no longer there.
    if whole {
        let gone = known.into_iter().filter(|id| !seen.contains(id)).collect();
        if db.whatsapp_templates_gone(gone, began).await? > 0 {
            news::changed(shared, &[Part::Templates], None);
        }
    }
    Ok(most)
}

/// Says how far the first copy is.
async fn copying(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
    so_far: i32,
) -> anyhow::Result<()> {
    let by = WhatsAppBy::Blank;
    let changed = db.change_whatsapp_row::<WhatsAppAccount>(by, &[account], move |row| {
        row.templates_copying = Some(so_far);
    });
    changed.await?;
    news::changed(shared, &[Part::Standing], None);
    Ok(())
}

/// The id of a template that Meta isn't deleting. Also of one that Blank can't read.
fn still_there(said: &Value) -> Option<String> {
    let going = matches!(
        said["status"].as_str(),
        Some("DELETED" | "PENDING_DELETION")
    );
    let id = said["id"].as_str().filter(|_| !going)?;
    Some(id.to_string())
}

async fn take_in(
    shared: &Arc<Shared>,
    db: &Database,
    said: &[Value],
    beside: &Beside,
    asked_at: i64,
) -> anyhow::Result<usize> {
    // Meta makes some by itself, for a campaign or of a message written without one.
    let made = |one: &Value| {
        one["name"]
            .as_str()
            .is_some_and(|name| name.starts_with(MADE))
    };
    let by_itself = |one: &&Value| Chooses::is_one(one) || made(one);
    let found = said.iter().filter(|one| !by_itself(one));
    let mut found: Vec<TemplateAtMeta> = found.filter_map(TemplateAtMeta::read).collect();
    group_link::fill_in(shared, db, &mut found).await;
    let usual = beside.usual;
    let rows: Vec<WhatsAppTemplate> = found
        .into_iter()
        .map(|found| row::from_meta(found, &beside.flows, usual, asked_at))
        .collect();
    // Meta can't have them in their groups yet.
    let new_at_meta = Arc::new(Mutex::new(BTreeSet::new()));
    let new = new_at_meta.clone();
    let changed = db.whatsapp_templates_came(rows, move |here, came| {
        let was_new = here.meta_id.is_none();
        row::take_over(here, came, asked_at, usual);
        if let Some(group) = here.group_name.clone().filter(|_| was_new) {
            new.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(group);
        }
    });
    let changed = changed.await?.len();
    let groups = std::mem::take(&mut *new_at_meta.lock().unwrap_or_else(PoisonError::into_inner));
    for group in groups {
        meta_groups::joined(shared, db, &group).await;
    }
    Ok(changed)
}

/// What has to be known beside a list of Meta's.
struct Beside {
    /// The names of the flows by Meta's ids.
    flows: HashMap<String, String>,
    /// What Meta may change in every offer.
    usual: OfferChanges,
}

impl Beside {
    async fn read(db: &Database) -> anyhow::Result<Beside> {
        let account = db.whatsapp_account(WhatsAppBy::Blank).await?;
        Ok(Beside {
            flows: db.whatsapp_flow_names().await?.into_iter().collect(),
            usual: account.as_ref().map(offers::usual).unwrap_or_default(),
        })
    }
}

/// Asks Meta for one template and takes it in, or takes it out when Meta no longer has it.
pub(in crate::whatsapp) async fn one(
    shared: &Arc<Shared>,
    db: &Database,
    account: &str,
    id: &str,
) -> anyhow::Result<()> {
    let meta = match Meta::of(shared, account) {
        Ok(meta) => meta,
        // Without the key nobody can ask, now or later.
        Err(MetaError::NoKey) => return Ok(()),
        Err(error) => return Err(why(error)),
    };
    let asked_at = now();
    let with = json!({ "fields": TemplateAtMeta::FIELDS });
    match meta.ask(Method::GET, id, &with).await {
        Ok(said) => {
            let beside = Beside::read(db).await?;
            take_in(shared, db, &[said], &beside, asked_at).await?;
        }
        Err(MetaError::No(no)) if no.number == 100 && no.sub == Some(NOT_THERE) => {
            let by = WhatsAppBy::Blank;
            let found = db.whatsapp_row_of_meta::<WhatsAppTemplate>(by, id);
            if let Some(found) = found.await? {
                let since = told::was_approved(&found).then_some(asked_at);
                db.whatsapp_template_deleted(&found.name, &found.language, since)
                    .await?;
            }
        }
        Err(error) => return Err(why(error)),
    }
    Ok(())
}

/// Why Meta gave nothing, for the log: only its numbers.
pub(in crate::whatsapp) fn why(error: MetaError) -> anyhow::Error {
    match error {
        MetaError::No(no) => anyhow::anyhow!("Meta said no with number {}", no.number),
        MetaError::NoKey => anyhow::anyhow!("there is no key for the account"),
        MetaError::NotReached | MetaError::NoAnswer => anyhow::anyhow!("Meta gave no answer"),
    }
}
