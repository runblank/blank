//! What somebody does with a call. Each step changes the call as the person who does it, so
//! Postgres decides whether they may, and only then is Meta asked.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use blank_db::{WhatsAppBy, WhatsAppCall};
use blank_protocol::{
    Failure,
    whatsapp::{CallStep, CallStepped},
};
use blank_whatsapp::Refusal;
use serde_json::json;

use super::{ENDED, RINGING, ask, moment, now, over, told};
use crate::whatsapp::functions::{Work, broke};

type Done = Result<(), Vec<Refusal>>;

/// Does one thing with a call, and gives how it stands then.
pub(in crate::whatsapp) async fn step(
    work: &Work,
    asked: CallStep,
) -> Result<CallStepped, Failure> {
    let (call, done) = match asked {
        CallStep::Take { call } => {
            let done = take(work, &call).await;
            (call, done)
        }
        CallStep::End { call } => {
            let done = end(work, &call).await;
            (call, done)
        }
    };
    Ok(CallStepped {
        call: now(&work.shared, &work.person, &work.db, &call).await?,
        refused: done.err().unwrap_or_default(),
    })
}

/// Takes a call that rings. Whoever is second finds it taken.
async fn take(work: &Work, call: &str) -> Done {
    not_on_a_call(work).await?;
    let (login, name) = (work.person.login().to_string(), work.name().await);
    let rings = |row: &WhatsAppCall| row.from_customer && row.state == RINGING;
    let taken = change_if(
        work,
        call,
        move |row| rings(row) && row.login.is_none(),
        move |row| {
            row.login = Some(login);
            row.taken_by = name;
        },
    );
    if let Some(row) = taken.await? {
        told(&work.shared, &row);
    }
    Ok(())
}

/// Ends a call of the person, or declines one that rings.
async fn end(work: &Work, call: &str) -> Done {
    let login = work.person.login().to_string();
    let may = move |row: &WhatsAppCall| {
        row.state != ENDED && (row.login.is_none() || row.login.as_deref() == Some(&login))
    };
    let Some(row) = change_if(work, call, may, |row| over(row, moment())).await? else {
        return Ok(());
    };
    work.shared.whatsapp.calls.sounds().remove(&row.id);
    told(&work.shared, &row);
    let action = match row.from_customer && !row.answered {
        true => "reject",
        false => "terminate",
    };
    // The customer hears that nobody is there a little later when Meta isn't reached.
    let _ = ask(&work.shared, &row, action, json!({})).await;
    Ok(())
}

async fn not_on_a_call(work: &Work) -> Done {
    let open = work.db.whatsapp_calls_open(WhatsAppBy::Person);
    let mut open = open.await.map_err(broke)?.into_iter();
    match open.any(|row| row.login.as_deref() == Some(work.person.login())) {
        true => Err(vec![Refusal::new("You're on a call. End it first.")]),
        false => Ok(()),
    }
}

/// Changes a call as the person when it still is as it has to be, and gives it then. Nobody
/// else changes it in between.
async fn change_if(
    work: &Work,
    call: &str,
    still: impl FnOnce(&WhatsAppCall) -> bool + Send + 'static,
    change: impl FnOnce(&mut WhatsAppCall) + Send + 'static,
) -> Result<Option<WhatsAppCall>, Vec<Refusal>> {
    let was = Arc::new(AtomicBool::new(false));
    let is = was.clone();
    let changed = work
        .db
        .change_whatsapp_row(WhatsAppBy::Person, &[call], move |row| {
            if still(row) {
                is.store(true, Ordering::Relaxed);
                change(row);
            }
        });
    let row = changed.await.map_err(broke)?;
    Ok(row.filter(|_| was.load(Ordering::Relaxed)))
}
