//! The lists of people at Meta that it chooses from. Each campaign has its own, with only the
//! phone number of each and what their message says.

use std::collections::BTreeMap;

use blank_db::{Database, WhatsAppAccount};
use blank_whatsapp::{ChosenTemplate, Refusal, digits};
use jiff::Timestamp;
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::whatsapp::{
    functions::broke,
    meta::{Meta, MetaError},
};

/// How many people Meta takes at once.
const AT_ONCE: u32 = 10_000;

/// What people are taken out with.
const ONLY_PHONES: [&str; 1] = ["PHONE_PLAIN"];

/// Makes an empty list, and gives Meta's id of it.
pub(super) async fn make(
    meta: &Meta<'_>,
    account: &WhatsAppAccount,
    name: &str,
) -> Result<String, MetaError> {
    place(meta, account).await?;
    let path = format!("{}/subscriberlist", account.id);
    let said = meta
        .ask(Method::POST, &path, &json!({ "name": name }))
        .await?;
    id(&said["subscriber_list_id"])
}

fn id(said: &Value) -> Result<String, MetaError> {
    let id = said.as_str().ok_or(MetaError::NoAnswer)?;
    Ok(id.to_string())
}

/// Meta keeps the lists of an account in one place, which is made once.
async fn place(meta: &Meta<'_>, account: &WhatsAppAccount) -> Result<(), MetaError> {
    const ID: &str = "messaging_customer_base_id";
    let usual = format!("{}/default_messaging_customer_base", account.id);
    let said = meta.ask(Method::GET, &usual, &Value::Null).await?;
    if said["default_messaging_customer_base_id"].is_string() {
        return Ok(());
    }
    let business = account.business_id.as_ref().ok_or(MetaError::NoKey)?;
    let all = format!("{business}/messaging_customer_base");
    let said = meta.ask(Method::GET, &all, &Value::Null).await?;
    let base = match id(&said["messaging_customer_bases"][0]["id"]) {
        Ok(base) => base,
        Err(_) => {
            let with = json!({ "messaging_customer_base_name": account.business });
            id(&meta.ask(Method::POST, &all, &with).await?[ID])?
        }
    };
    let said = meta.ask(Method::POST, &usual, &json!({ ID: base })).await;
    said.map(drop)
}

/// Puts everybody of a campaign whom Meta may choose into its list. With `anew`, nobody who was
/// in it before stays.
pub(super) async fn fill(
    meta: &Meta<'_>,
    db: &Database,
    (campaign, list): (&str, &str),
    template: &ChosenTemplate,
    anew: bool,
) -> Result<(), Vec<Refusal>> {
    let path = format!("{list}/{}", if anew { "usersreplace" } else { "users" });
    // Each time people are handed over needs another number.
    let session = Timestamp::now().as_microsecond();
    let read = async |after| {
        let people = db.whatsapp_choices(campaign, after, AT_ONCE).await;
        people.map_err(broke)
    };
    let (mut part, mut people) = (1, read(0).await?);
    while let Some(last) = people.last() {
        let next = read(last.place).await?;
        let rows = people.iter().map(|person| {
            let values = Value::Object(person.values.0.clone());
            let values = BTreeMap::deserialize(values).unwrap_or_default();
            template.person(&person.phone, &values)
        });
        let rows: Vec<Value> = rows.collect();
        let with = json!({
            "payload": { "schema": ChosenTemplate::ABOUT, "data": rows },
            "session": {
                "session_id": session, "batch_seq": part, "last_batch_flag": next.is_empty(),
            },
        });
        let said = meta.ask(Method::POST, &path, &with).await;
        said.map_err(|no| vec![no.refusal()])?;
        (part, people) = (part + 1, next);
    }
    Ok(())
}

/// Takes people out of a list, so that Meta can't choose them any more.
pub(super) async fn take_out(
    meta: &Meta<'_>,
    list: &str,
    phones: &[String],
) -> Result<(), MetaError> {
    let path = format!("{list}/users");
    for phones in phones.chunks(AT_ONCE as usize) {
        let rows: Vec<Value> = phones.iter().map(|phone| json!([digits(phone)])).collect();
        let with = json!({
            "payload": { "schema": ONLY_PHONES, "data": rows },
            "session": { "session_id": Timestamp::now().as_microsecond() },
        });
        meta.ask(Method::DELETE, &path, &with).await?;
    }
    Ok(())
}

/// Deletes a list. Nothing depends on it any more, so nobody has to know when that fails.
pub(super) async fn forget(meta: &Meta<'_>, list: &str) {
    if let Err(no) = meta.ask(Method::DELETE, list, &Value::Null).await {
        tracing::info!(reason = no.refusal().why, "a list of people stays at Meta");
    }
}
