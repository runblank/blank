//! What Meta says about a number only when it is asked for each thing by itself: the blue
//! tick, the PIN, the username, where its messages are kept, and what is wrong with it.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use anyhow::Context;
use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::{MoreOfNumber, PersonStep};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{blue_tick, storage, username::is_shown};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{
        account_news::look_again,
        ask_person,
        meta::{Meta, MetaError},
        news,
        templates::copy::why,
    },
};

/// How long what Meta said is good enough, in seconds.
const FRESH: i64 = 60;

/// When Blank last looked because somebody opened the page.
#[derive(Default)]
pub(in crate::whatsapp) struct Looked(AtomicI64);

/// Somebody looks at the account or at what is set for a number. Meta doesn't tell of
/// everything that changes, so it is asked again unless that was done just now.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>) {
    let (last, now) = (&shared.whatsapp.looked.0, unix_secs() as i64);
    let before = last.load(Ordering::Relaxed);
    // Two windows that open at once ask once.
    let first = || last.compare_exchange(before, now, Ordering::Relaxed, Ordering::Relaxed);
    if now < before + FRESH || first().is_err() {
        return;
    }
    let shared = shared.clone();
    tokio::spawn(async move {
        if let Err(error) = look_now(&shared).await {
            tracing::info!(reason = %format!("{error:#}"), "an account was not looked at");
        }
    });
}

async fn look_now(shared: &Arc<Shared>) -> anyhow::Result<()> {
    let _alone = shared.whatsapp.alone.lock().await;
    let db = shared.database().context("the workspace is not open")?;
    let by = WhatsAppBy::Blank;
    let how = async || {
        let account = db.whatsapp_account(by).await?;
        anyhow::Ok((account, db.whatsapp_numbers(by).await?))
    };
    let before = how().await?;
    let Some(account) = before.0.as_ref().map(|account| account.id.clone()) else {
        return Ok(());
    };
    look_again(shared, &db, &account, None).await?;
    let after = how().await?;
    if after
        .0
        .as_ref()
        .is_some_and(|account| account.verified_at.is_some())
    {
        ask_person::done(shared, &db, &[PersonStep::VerifyBusiness], "").await;
    }
    // Whoever has the page open reads it again only when something is different.
    if after != before {
        news::changed(shared, &[Part::Standing, Part::Number], None);
    }
    Ok(())
}

/// Asks Meta and keeps it. What Meta doesn't say stays as it was.
pub(in crate::whatsapp) async fn look(shared: &Shared, number: &WhatsAppNumber) {
    let (Some(db), Some(account), Some(id)) =
        (shared.database(), &number.account_id, &number.meta_id)
    else {
        return;
    };
    let Ok(meta) = Meta::of(shared, account) else {
        return;
    };
    // What a number doesn't have, Meta never says. Anything else is asked for again.
    let missed = |error: MetaError| {
        if error.is_for_now() {
            shared
                .whatsapp
                .missed("something about a number was not read", &why(error));
        }
    };
    let more = MoreOfNumber::read(&fields(&meta, id, missed).await);
    let none = json!({});
    let get = async |what: &str| {
        let path = format!("{id}/{what}");
        let said = meta.ask(Method::GET, &path, &none).await;
        said.map_err(missed).ok()
    };
    let name = get("username").await.map(|said| {
        let name = said["username"].as_str().map(str::to_string);
        (is_shown(&said), name)
    });
    let (username, reserved) = match name {
        Some((true, Some(name))) => (Some(Some(name)), None),
        Some((false, Some(name))) => (Some(None), Some(vec![name])),
        Some((_, None)) => {
            let free = get("username_suggestions").await;
            (Some(None), free.map(|said| names(&said)))
        }
        None => (None, None),
    };
    let settings = match number.on_phone {
        true => None,
        false => get("settings").await,
    };
    let kept_in = settings.map(|said| storage::read(&said["storage_configuration"]));
    let now = unix_secs() as i64;
    let changed = db.change_whatsapp_row(WhatsAppBy::Blank, &[&number.name], move |row| {
        let row: &mut WhatsAppNumber = row;
        if let Some(tick) = more.blue_tick {
            blue_tick::take_over(row, tick, now);
        }
        if let Some(has_pin) = more.has_pin.filter(|_| !row.on_phone) {
            let since = row.pin_set_at.unwrap_or(row.connected_at);
            row.pin_set_at = has_pin.then_some(since);
        }
        if let Some(problem) = more.problem {
            row.problem = problem;
        }
        if let Some(username) = username {
            row.username = username;
        }
        if let Some(reserved) = reserved {
            row.username_reserved = reserved;
        }
        if let Some(kept_in) = kept_in {
            row.storage = kept_in;
        }
    });
    if let Err(error) = changed.await {
        tracing::warn!(reason = %format!("{error:#}"), "what Meta says of a number was not kept");
    }
}

/// Asks for all of it at once, and one by one when Meta doesn't have something of it for this
/// number.
async fn fields(meta: &Meta<'_>, id: &str, missed: impl Fn(MetaError)) -> Value {
    let ask = async |fields: &str| {
        let with = json!({ "fields": fields });
        meta.ask(Method::GET, id, &with).await
    };
    match ask(&MoreOfNumber::FIELDS.join(",")).await {
        Ok(said) => said,
        Err(MetaError::No(_)) => {
            let mut all = Map::new();
            for field in MoreOfNumber::FIELDS {
                match ask(field).await {
                    Ok(Value::Object(said)) => all.extend(said),
                    Ok(_) => {}
                    Err(error) => missed(error),
                }
            }
            all.into()
        }
        Err(error) => {
            missed(error);
            Value::Null
        }
    }
}

/// The usernames Meta keeps free for the business.
pub(super) fn names(said: &Value) -> Vec<String> {
    let parts = said["data"].as_array().into_iter().flatten();
    let names = parts.flat_map(|part| part["username_suggestions"].as_array());
    let names = names.flatten().filter_map(Value::as_str);
    names.map(str::to_string).collect()
}
