//! Calls: who takes one that rings, and passing on between a person's computer and Meta how
//! the two reach each other. The voices go straight from one to the other and never through
//! here.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use blank_db::{Database, WhatsAppBy, WhatsAppCall, WhatsAppChat, WhatsAppNumber};
use blank_protocol::{
    Failure,
    whatsapp::{CallNow, CallSettings, CallState, Part},
};
use blank_whatsapp::Clock;
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::{meta::MetaError, news, reading::failed, send};
use crate::{
    person::Person,
    shared::{Shared, unix_secs},
};

mod at_meta;
mod came;
mod ends;
mod look;
mod make;
mod merge;
mod permission;
mod phone_system;
mod set;
mod settings;
mod step;

use came::RINGS_AT_MOST;

pub(super) use came::came;
pub(crate) use ends::work;
pub(super) use look::look;
pub(super) use make::in_the_way;
pub(super) use permission::{ask_again_at, asked, carries_question};
pub(super) use phone_system::set_phone_system;
pub(super) use set::set_calls;
pub(super) use step::step;

/// The states of a call, as its table has them.
const RINGING: &str = "ringing";
const TALKING: &str = "talking";
const ENDED: &str = "ended";

/// What was said of the sound of each call that isn't over, by the call's id here. It is only
/// in memory, because it is of no use once the call is over, and nothing prints it.
#[derive(Default)]
pub(super) struct Calls {
    sounds: Mutex<HashMap<String, Sound>>,
    /// Held from asking Meta to call somebody until the call is in the list, so that what Meta
    /// tells about it can wait for that.
    making: tokio::sync::Mutex<()>,
    /// Held while the settings of a number are changed here and at Meta.
    setting: tokio::sync::Mutex<()>,
    /// Meta told something about a call, and one began or was taken, so that it has to end
    /// sometime.
    pub(super) came: Notify,
    began: Notify,
}

#[derive(Clone, Default)]
struct Sound {
    /// Meta's offer, or its answer to the offer of a computer.
    theirs: Option<String>,
    /// The answer of the computer of whoever took the call.
    ours: Option<String>,
}

impl Calls {
    fn sounds(&self) -> MutexGuard<'_, HashMap<String, Sound>> {
        self.sounds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sound(&self, call: &str) -> Sound {
        self.sounds().get(call).cloned().unwrap_or_default()
    }
}

/// How a call stands for the person who asks.
pub(super) async fn now(
    shared: &Shared,
    person: &Person,
    db: &Database,
    call: &str,
) -> Result<Option<CallNow>, Failure> {
    let by = WhatsAppBy::Person;
    let row = db.whatsapp_row::<WhatsAppCall>(by, &[call]).await;
    let Some(row) = row.map_err(failed)? else {
        return Ok(None);
    };
    let chat = db.whatsapp_row::<WhatsAppChat>(by, &[&row.chat]).await;
    let Some(chat) = chat.map_err(failed)? else {
        return Ok(None);
    };
    let state = state(&row, person.login());
    let on_it = row.login.as_deref() == Some(person.login()) && state != CallState::Ended;
    Ok(Some(CallNow {
        sound: on_it
            .then(|| shared.whatsapp.calls.sound(&row.id).theirs)
            .flatten(),
        state,
        call: row.id,
        chat: row.chat,
        person: chat.person,
        phone: chat.phone,
        number: row.number,
        from_customer: row.from_customer,
    }))
}

/// How far a call is for the person with this login.
fn state(row: &WhatsAppCall, login: &str) -> CallState {
    let mine = row.login.as_deref().map(|taken| taken == login);
    match (row.state.as_str(), mine) {
        (RINGING, None) => CallState::Ringing,
        (RINGING, Some(true)) if row.from_customer => CallState::Taken,
        (RINGING, Some(true)) => CallState::Ringing,
        (TALKING, Some(true)) => CallState::Talking {
            since: row.answered_at.unwrap_or(row.started_at),
        },
        (RINGING | TALKING, _) => CallState::Elsewhere,
        _ => CallState::Ended,
    }
}

/// Puts down that a call is over, once. One of a customer that nobody took is missed.
fn over(row: &mut WhatsAppCall, at: i64) {
    if row.state == ENDED {
        return;
    }
    row.state = ENDED.to_string();
    row.ended_at = Some(at);
    match row.answered_at {
        Some(from) => row.seconds = (at - from).clamp(1, i32::MAX.into()) as i32,
        None if row.from_customer => {
            row.missed = true;
            row.login = None;
            row.taken_by = None;
        }
        None => {}
    }
}

/// Tells every window and Meta that a call has ended here.
async fn hung_up(shared: &Arc<Shared>, row: &WhatsAppCall) {
    shared.whatsapp.calls.sounds().remove(&row.id);
    told(shared, row);
    let action = match row.from_customer && !row.answered {
        true => "reject",
        false => "terminate",
    };
    // The customer hears that nobody is there a little later when Meta isn't reached.
    let _ = ask(shared, row, action, json!({})).await;
}

/// Tells every window that a call changed: whether it rings, the list and its chat.
fn told(shared: &Arc<Shared>, row: &WhatsAppCall) {
    let parts = [Part::Standing, Part::Calls, Part::Chats, Part::Messages];
    news::changed(shared, &parts, Some(&row.chat));
}

/// How a number takes calls.
async fn settings_of(db: &Database, number: &str) -> anyhow::Result<CallSettings> {
    let number = db.whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[number]);
    let number = number.await?.unwrap_or_default();
    let clock = Clock::of(Some(db.time_zone()));
    Ok(settings::known(&number, &clock, moment()))
}

/// Asks Meta to do something with a call.
async fn ask(
    shared: &Shared,
    row: &WhatsAppCall,
    action: &str,
    mut with: Value,
) -> Result<(), MetaError> {
    let db = shared.database().ok_or(MetaError::NoKey)?;
    let number = db.whatsapp_row(WhatsAppBy::Blank, &[&row.number]).await;
    let number: Option<WhatsAppNumber> = number.map_err(|_| MetaError::NotReached)?;
    let number = number.ok_or(MetaError::NoKey)?;
    with["messaging_product"] = json!("whatsapp");
    with["call_id"] = json!(row.meta_id);
    with["action"] = json!(action);
    let asked = send::post_to(shared, &number, "calls", &with);
    asked.await.map(drop)
}

fn moment() -> i64 {
    unix_secs() as i64
}
