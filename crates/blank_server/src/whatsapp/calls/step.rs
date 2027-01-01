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
use serde_json::{Value, json};

use super::{
    ENDED, RINGING, TALKING, ask, at_meta::recorded, make::make, moment, now, over, settings_of,
    told,
};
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
        CallStep::Answer { call, sound } => {
            let done = answer(work, &call, sound).await;
            (call, done)
        }
        CallStep::Connected { call } => {
            let done = connected(work, &call).await;
            (call, done)
        }
        CallStep::End { call } => {
            let done = end(work, &call).await;
            (call, done)
        }
        CallStep::Make { chat, sound } => match make(work, &chat, sound).await {
            Ok(call) => (call, Ok(())),
            Err(refused) => {
                return Ok(CallStepped {
                    call: None,
                    refused,
                });
            }
        },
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

/// Hands on how this computer is reached. A call that Meta doesn't connect rings again for
/// everybody.
async fn answer(work: &Work, call: &str, sound: String) -> Done {
    let Some(row) = mine(work, call).await?.filter(waits) else {
        return Ok(());
    };
    let with = json!({ "session": session(&sound) });
    if let Err(no) = ask(&work.shared, &row, "pre_accept", with).await {
        let free = change_if(work, call, waits, |row| {
            row.login = None;
            row.taken_by = None;
        });
        if let Some(row) = free.await? {
            told(&work.shared, &row);
        }
        return Err(vec![no.refusal()]);
    }
    let calls = &work.shared.whatsapp.calls;
    calls.sounds().entry(row.id).or_default().ours = Some(sound);
    Ok(())
}

/// Both sides are connected, so Meta lets the customer hear who answers. Meta wants the same
/// words about the sound once more.
async fn connected(work: &Work, call: &str) -> Done {
    let ours = work.shared.whatsapp.calls.sound(call).ours;
    let row = mine(work, call).await?.filter(waits);
    let (Some(row), Some(ours)) = (row, ours) else {
        return Ok(());
    };
    let settings = settings_of(&work.db, &row.number).await.map_err(broke)?;
    let mut with = recorded(&settings);
    with.insert("session".to_string(), session(&ours));
    if let Err(no) = ask(&work.shared, &row, "accept", with.into()).await {
        // Nobody else can take it once one computer is connected.
        end(work, call).await?;
        return Err(vec![no.refusal()]);
    }
    let talks = change_if(work, call, waits, |row| {
        row.state = TALKING.to_string();
        row.answered = true;
        row.answered_at = Some(moment());
    });
    if let Some(row) = talks.await? {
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

/// A customer's call that somebody has taken and that isn't connected yet.
fn waits(row: &WhatsAppCall) -> bool {
    row.from_customer && row.state == RINGING && row.login.is_some()
}

/// The call when the person who asks is on it.
async fn mine(work: &Work, call: &str) -> Result<Option<WhatsAppCall>, Vec<Refusal>> {
    let row = work.db.whatsapp_row(WhatsAppBy::Person, &[call]);
    let row: Option<WhatsAppCall> = row.await.map_err(broke)?;
    Ok(row.filter(|row| row.login.as_deref() == Some(work.person.login())))
}

pub(super) async fn not_on_a_call(work: &Work) -> Done {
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

/// What a computer says of its sound, as Meta wants it for a customer's call.
fn session(answer: &str) -> Value {
    json!({ "sdp_type": "answer", "sdp": answer })
}
