//! What somebody sees first who comes from an ad. Meta has the greetings of an account, and the
//! person chooses one of them for an ad in Ads Manager.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use anyhow::Context;
use blank_db::{WhatsAppBy, WhatsAppLink, WhatsAppLinks};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{
    Refusal, SaveAdGreeting, refusals::numbers::greeting_in_use, rules::links::check_ad_greeting,
};
use reqwest::Method;
use serde_json::{Value, json};

use super::{Found, account, add, change, now, number};
use crate::{
    shared::Shared,
    whatsapp::{
        functions::{Answer, Came, Step, Work, nothing_stops},
        may,
        meta::{Meta, MetaError},
        news,
    },
};

/// Under this word a greeting says whether a running ad uses it.
const AD_RUNNING: &str = "ad_running";

/// How long it is good enough to know which greetings are in use, in seconds.
const FRESH: i64 = 60;

/// How many greetings are read at once.
const AT_ONCE: u32 = 500;

/// How a greeting stands at Meta.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    Free,
    InUse,
    Gone,
}

pub(in crate::whatsapp) async fn save_ad_greeting(
    work: &Work,
    with: SaveAdGreeting,
    step: Step,
) -> Answer<SaveAdGreeting> {
    if let Some(name) = &with.number {
        number(work, name).await?;
    }
    let questions = with.questions.iter().map(|asks| asks.trim().to_string());
    let with = SaveAdGreeting {
        name: with.name.trim().to_string(),
        text: with.text.trim().to_string(),
        questions: questions.filter(|asks| !asks.is_empty()).collect(),
        first_message: with.first_message.trim().to_string(),
        ..with
    };
    let of = WhatsAppLinks::AdGreetings;
    let found = Found::look(work, of, &with.name, with.was.as_deref()).await?;
    let warned = nothing_stops(check_ad_greeting(&with, found.taken))?;
    let account = account(work).await?.id;
    let before = found.row.clone().unwrap_or_default();
    let stands = match &found.row {
        Some(row) => stands(work, &account, row).await,
        None => Stands::Gone,
    };
    if stands == Stands::InUse {
        return Err(vec![greeting_in_use()]);
    }
    if step == Step::Check {
        return Ok((Came::Would(json!(with)), warned));
    }

    let mut after = WhatsAppLink {
        kind: "ad greeting".to_string(),
        name: with.name,
        number: with.number.or(before.number.clone()),
        text: with.text,
        is_on: false,
        edited_at: now(),
        meta_id: before.meta_id.clone().filter(|_| stands == Stands::Free),
        ..before
    };
    let set = [
        ("questions", json!(with.questions)),
        ("first_message", json!(with.first_message)),
        (AD_RUNNING, json!(false)),
    ];
    let set = set.map(|(name, value)| (name.to_string(), value));
    after.content.extend(set);
    let told = async {
        let told = tell(work, &account, after.clone()).await;
        told.map_err(|no| vec![no.refusal()])
    };
    let row = match found.row {
        Some(before) => change(work, before, &after, told).await?,
        None => {
            may::add(&work.db, after.clone()).await?;
            let row = told.await?;
            let forget = forget(work, &account, &row);
            add(work, row.clone(), forget).await?
        }
    };
    news::changed(&work.shared, &[Part::Links, Part::Standing], None);
    let gives = SaveAdGreeting {
        name: row.name,
        number: row.number,
        text: row.text,
        questions: with.questions,
        first_message: with.first_message,
        was: None,
    };
    Ok((Came::Done(gives), warned))
}

fn path(account: &str) -> String {
    format!("{account}/welcome_message_sequences")
}

/// Gives Meta a greeting, which then has Meta's id.
async fn tell(work: &Work, account: &str, row: WhatsAppLink) -> Result<WhatsAppLink, MetaError> {
    let mut shows = json!({ "text": row.text });
    let first = row.content["first_message"].as_str().unwrap_or_default();
    if !first.is_empty() {
        shows["autofill_message"] = json!({ "content": first });
    }
    let questions = row.content["questions"].as_array().into_iter().flatten();
    let questions: Vec<Value> = questions.map(|asks| json!({ "title": asks })).collect();
    if !questions.is_empty() {
        shows["ice_breakers"] = questions.into();
    }
    let mut with = json!({ "name": row.name, "welcome_message_sequence": shows });
    if let Some(id) = &row.meta_id {
        with["sequence_id"] = id.as_str().into();
    }
    let meta = Meta::of(&work.shared, account)?;
    let said = meta.ask(Method::POST, &path(account), &with).await?;
    let id = said["sequence_id"].as_str().map(str::to_string);
    let id = id.or(row.meta_id).ok_or(MetaError::NoAnswer)?;
    Ok(WhatsAppLink {
        meta_id: Some(id),
        ..row
    })
}

/// Meta's ids of the greetings it has, or of the one that is asked for, and whether a running ad
/// uses each.
async fn listed(
    meta: &Meta<'_>,
    account: &str,
    only: Option<&str>,
) -> Result<Vec<(String, bool)>, MetaError> {
    let with = match only {
        Some(id) => json!({ "sequence_id": id }),
        None => json!({ "limit": AT_ONCE }),
    };
    let said = meta.ask(Method::GET, &path(account), &with).await?;
    let all = said.as_array().or_else(|| said["data"].as_array());
    let all = all.ok_or(MetaError::NoAnswer)?.iter();
    let one = |one: &Value| {
        let id = one["sequence_id"].as_str()?.to_string();
        Some((id, one["is_used_in_ad"] == true))
    };
    Ok(all.filter_map(one).collect())
}

/// Asks Meta how a greeting stands. Without an answer it is as Blank knew it last.
async fn stands(work: &Work, account: &str, row: &WhatsAppLink) -> Stands {
    let known = match runs(row) {
        true => Stands::InUse,
        false => Stands::Free,
    };
    let Some(id) = row.meta_id.as_deref() else {
        return known;
    };
    let Ok(meta) = Meta::of(&work.shared, account) else {
        return known;
    };
    match listed(&meta, account, Some(id)).await {
        Ok(all) => match all.iter().find(|(there, _)| there == id) {
            Some((_, true)) => Stands::InUse,
            Some((_, false)) => Stands::Free,
            None => Stands::Gone,
        },
        Err(_) => known,
    }
}

fn runs(row: &WhatsAppLink) -> bool {
    row.content.get(AD_RUNNING) == Some(&Value::Bool(true))
}

/// Meta forgets a greeting.
async fn forget(work: &Work, account: &str, row: &WhatsAppLink) -> Result<(), MetaError> {
    let Some(id) = &row.meta_id else {
        return Ok(());
    };
    let meta = Meta::of(&work.shared, account)?;
    let (path, with) = (path(account), json!({ "sequence_id": id }));
    meta.ask(Method::DELETE, &path, &with).await.map(drop)
}

/// Removes a greeting at Meta, or says what it would do.
pub(super) async fn remove(
    work: &Work,
    row: &WhatsAppLink,
    step: Step,
) -> Result<(), Vec<Refusal>> {
    let account = account(work).await?.id;
    match stands(work, &account, row).await {
        Stands::InUse => Err(vec![greeting_in_use()]),
        Stands::Free if step == Step::Do => {
            let gone = forget(work, &account, row).await;
            gone.map_err(|no| vec![no.refusal()])
        }
        Stands::Free | Stands::Gone => Ok(()),
    }
}

/// When Blank last asked which greetings are in use.
#[derive(Default)]
pub(in crate::whatsapp) struct Looked(AtomicI64);

/// Somebody looks at the greetings. Ads begin and end at Meta, so Meta is asked again unless
/// that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    let (last, now) = (&shared.whatsapp.greetings.0, now());
    let before = last.load(Ordering::Relaxed);
    let again = now >= before + FRESH;
    // Two windows that open at once ask once.
    let first = || last.compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed);
    if !again || first().is_err() {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        match look(&shared).await {
            Ok(true) => news::changed(&shared, &[Part::Links], None),
            Ok(false) => {}
            Err(error) => {
                tracing::info!(reason = %format!("{error:#}"), "the greetings were not read");
            }
        }
    });
}

/// Keeps which greetings are in use, and gives whether that is something else than before.
async fn look(shared: &Shared) -> anyhow::Result<bool> {
    let by = WhatsAppBy::Blank;
    let db = shared.database().context("the workspace is not open")?;
    let Some(account) = db.whatsapp_account(by).await? else {
        return Ok(false);
    };
    let no = |_: MetaError| anyhow::anyhow!("Meta did not say which there are");
    let meta = Meta::of(shared, &account.id).map_err(no)?;
    let mut changed = false;
    for (id, used) in listed(&meta, &account.id, None).await.map_err(no)? {
        let row = db.whatsapp_row_of_meta::<WhatsAppLink>(by, &id).await?;
        let Some(row) = row.filter(|row| row.kind == "ad greeting" && runs(row) != used) else {
            continue;
        };
        let place = row.place.to_string();
        let kept = db.change_whatsapp_row::<WhatsAppLink>(by, &[&place], move |row| {
            row.content.insert(AD_RUNNING.to_string(), used.into());
            row.is_on = used;
        });
        changed |= kept.await?.is_some();
    }
    Ok(changed)
}
