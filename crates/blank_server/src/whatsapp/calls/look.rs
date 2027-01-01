//! Looking at Meta how a number takes calls. Meta tells when it is different, also when it
//! changed something by itself, and then Blank asks how it stands.

use std::sync::Arc;

use blank_db::{Stored, StoredObject, WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{Part, PhoneSystem};
use blank_whatsapp::Clock;
use reqwest::Method;
use serde_json::{Value, json};

use super::{at_meta::from_meta, moment, settings::known};
use crate::{
    shared::Shared,
    whatsapp::{
        meta::{Meta, MetaError},
        news,
    },
};

/// What Meta calls the two ways in which it can stop calls.
const STOPPED: &str = "RESTRICTED_BUSINESS_INITIATED_CALLING";
const STOPPED_IN: &str = "RESTRICTED_USER_INITIATED_CALLING";

/// Reads how a number takes calls at Meta, and keeps it.
pub(in crate::whatsapp) async fn look(shared: &Arc<Shared>, number: &WhatsAppNumber) {
    match read(shared, number).await {
        Ok(true) => news::changed(shared, &[Part::Standing, Part::Number], None),
        Ok(false) => {}
        Err(error) => {
            shared
                .whatsapp
                .missed("how a number takes calls was not read", &error);
        }
    }
}

/// Gives whether it is something else than before.
async fn read(shared: &Shared, number: &WhatsAppNumber) -> anyhow::Result<bool> {
    let (Some(account), Some(id), Some(db)) =
        (&number.account_id, &number.meta_id, shared.database())
    else {
        return Ok(false);
    };
    // Nobody here changes the settings between the asking and the keeping.
    let _alone = shared.whatsapp.calls.setting.lock().await;
    let mut calling = Value::Null;
    if !number.on_phone {
        let no = |_: MetaError| anyhow::anyhow!("Meta did not say what is set");
        let meta = Meta::of(shared, account).map_err(no)?;
        let path = format!("{id}/settings");
        let said = meta.ask(Method::GET, &path, &json!({})).await;
        calling = said.map_err(no)?["calling"].take();
        if !calling.is_object() {
            return Ok(false);
        }
    }
    let clock = Clock::of(Some(db.time_zone()));
    let about = |row: &WhatsAppNumber| {
        let stops = (row.calls_stopped_until, row.calls_in_stopped_until);
        let forced = row.voicemail_forced_at;
        (
            row.calls.clone(),
            row.phone_system.clone(),
            row.can_call,
            stops,
            forced,
        )
    };
    let before = about(number);
    let keep = move |row: &mut WhatsAppNumber| take_over(row, &calling, &clock);
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[&number.name], keep);
    Ok(kept.await?.is_some_and(|row| about(&row) != before))
}

/// Takes over what Meta says. The calls of a number on a phone ring there.
fn take_over(row: &mut WhatsAppNumber, calling: &Value, clock: &Clock) {
    if row.on_phone || !calling.is_object() {
        row.can_call = false;
        return;
    }
    let now = moment();
    row.phone_system = phone_system(&calling["sip"]);
    let settings = known(row, clock, now);
    from_meta(row, settings, calling);
    let stopped = |kind: &str| {
        let stops = calling["restrictions"]["restrictions_list"].as_array()?;
        let stop = stops.iter().find(|stop| stop["type"] == kind)?;
        let until = &stop["expiration"];
        until.as_i64().or_else(|| until.as_str()?.parse().ok())
    };
    row.calls_stopped_until = stopped(STOPPED);
    row.calls_stopped_why = row
        .calls_stopped_why
        .take()
        .filter(|_| row.calls_stopped_until.is_some());
    row.calls_in_stopped_until = stopped(STOPPED_IN);
}

fn phone_system(sip: &Value) -> Option<StoredObject> {
    let server = &sip["servers"][0];
    let system = PhoneSystem {
        server: server["hostname"].as_str()?.to_string(),
        port: server["port"].as_u64().unwrap_or(5061).try_into().ok()?,
    };
    match json!(system) {
        Value::Object(system) if sip["status"] == "ENABLED" => Some(Stored(system)),
        _ => None,
    }
}
