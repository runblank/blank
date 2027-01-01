//! Calls: who takes one that rings, and passing on between a person's computer and Meta how
//! the two reach each other. The voices go straight from one to the other and never through
//! here.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

use blank_db::{Database, WhatsAppBy, WhatsAppCall, WhatsAppChat};
use blank_protocol::{
    Failure,
    whatsapp::{CallNow, CallState},
};

use super::reading::failed;
use crate::{person::Person, shared::Shared};

/// The states of a call, as its table has them.
const RINGING: &str = "ringing";
const TALKING: &str = "talking";

/// What was said of the sound of each call that isn't over, by the call's id here. It is only
/// in memory, because it is of no use once the call is over, and nothing prints it.
#[derive(Default)]
pub(super) struct Calls {
    sounds: Mutex<HashMap<String, Sound>>,
}

#[derive(Clone, Default)]
struct Sound {
    /// Meta's offer, or its answer to the offer of a computer.
    theirs: Option<String>,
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
