//! What Meta says about a number only when it is asked for each thing by itself: the blue
//! tick, the PIN, the username, where its messages are kept, and what is wrong with it.

use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_whatsapp::MoreOfNumber;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{blue_tick, storage};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::meta::{Meta, MetaError},
};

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
    let more = MoreOfNumber::read(&fields(&meta, id).await);
    let none = json!({});
    let get = async |what: &str| {
        let path = format!("{id}/{what}");
        meta.ask(Method::GET, &path, &none).await.ok()
    };
    let username = get("username").await;
    let username = username.map(|said| said["username"].as_str().map(str::to_string));
    let reserved = match &username {
        Some(None) => get("username_suggestions").await.map(|said| names(&said)),
        _ => None,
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
async fn fields(meta: &Meta<'_>, id: &str) -> Value {
    let ask = async |fields: &str| {
        let with = json!({ "fields": fields });
        meta.ask(Method::GET, id, &with).await
    };
    match ask(&MoreOfNumber::FIELDS.join(",")).await {
        Ok(said) => said,
        Err(MetaError::No(_)) => {
            let mut all = Map::new();
            for field in MoreOfNumber::FIELDS {
                if let Ok(Value::Object(said)) = ask(field).await {
                    all.extend(said);
                }
            }
            all.into()
        }
        Err(_) => Value::Null,
    }
}

/// The usernames Meta keeps free for the business.
pub(super) fn names(said: &Value) -> Vec<String> {
    let parts = said["data"].as_array().into_iter().flatten();
    let names = parts.flat_map(|part| part["username_suggestions"].as_array());
    let names = names.flatten().filter_map(Value::as_str);
    names.map(str::to_string).collect()
}
