//! What Meta tells about a call. It tells it late, twice and in any order, so a call only ever
//! goes forward: what is over never rings again.

use std::sync::Arc;

use blank_db::{Database, WhatsAppCall, WhatsAppChat, WhatsAppFileOf};
use blank_whatsapp::{
    Clock,
    events::{CallCame, CallSaid},
};
use serde_json::json;

use super::{ENDED, RINGING, TALKING, ask, moment, over, settings::open_at, settings_of, told};
use crate::shared::Shared;

/// How long a call can ring, in seconds. Meta gives up after a minute at most.
pub(super) const RINGS_AT_MOST: i64 = 90;

/// Takes in one thing Meta told about a call with `who`. Gives false when Blank doesn't know
/// the call yet.
pub(in crate::whatsapp) async fn came(
    shared: &Arc<Shared>,
    db: &Database,
    who: Option<WhatsAppChat>,
    came: CallCame,
) -> anyhow::Result<bool> {
    if matches!(came.said, CallSaid::Begun { sound: None } | CallSaid::Rings) {
        // The phone system of the business takes it, or there is nothing new.
        return Ok(true);
    }
    let calls = &shared.whatsapp.calls;
    if came.from_customer != Some(true) {
        // Somebody of the team may be making this very call.
        drop(calls.making.lock().await);
    }
    // Only a call that Meta says the direction of can be a new one.
    let who = who.filter(|_| came.from_customer.is_some());
    let (said, at) = (came.said.clone(), came.at);
    let from_customer = came.from_customer.unwrap_or_default();
    let now = moment();
    let closed = match &who {
        Some(who) if from_customer && matches!(said, CallSaid::Begun { .. }) => {
            let settings = settings_of(db, &who.number).await?;
            !open_at(&settings, &Clock::of(Some(db.time_zone())), at)
        }
        _ => false,
    };
    let called = db.whatsapp_call_came(&came.id, who, move |call| {
        if call.id.is_empty() {
            call.from_customer = from_customer;
            call.state = RINGING.to_string();
            call.started_at = at;
        }
        hear(call, &said, at, now);
        if closed && call.state == RINGING {
            over(call, at);
        }
    });
    let Some(called) = called.await? else {
        return Ok(false);
    };
    let call = called.call;
    let file = match &came.said {
        CallSaid::Recorded { file } if call.recording.is_none() => {
            Some((WhatsAppFileOf::Recording, file))
        }
        CallSaid::Written { file } if call.lines.is_empty() => {
            Some((WhatsAppFileOf::Transcript, file))
        }
        _ => None,
    };
    if let Some((of, file)) = file {
        db.whatsapp_call_file(&call.id, of, file).await?;
        shared.whatsapp.files.notify_one();
    }
    let mut new = called.changed;
    if new && closed && !call.answered {
        turn_away(shared, call.clone());
    }
    if call.state == ENDED {
        calls.sounds().remove(&call.id);
    } else if let CallSaid::Begun { sound } = came.said {
        let mut sounds = calls.sounds();
        let known = &mut sounds.entry(call.id.clone()).or_default().theirs;
        new |= *known != sound;
        *known = sound;
    }
    if new {
        told(shared, &call);
        calls.began.notify_one();
    }
    Ok(true)
}

/// The business is closed, so nothing rings here and the customer hears that nobody is there,
/// or the voicemail.
fn turn_away(shared: &Arc<Shared>, call: WhatsAppCall) {
    let shared = shared.clone();
    // Other calls don't wait for Meta's answer.
    tokio::spawn(async move {
        let _ = ask(&shared, &call, "reject", json!({})).await;
    });
}

/// Puts what Meta told into a call.
fn hear(call: &mut WhatsAppCall, said: &CallSaid, at: i64, now: i64) {
    match said {
        CallSaid::Begun { .. } => {
            call.started_at = call.started_at.min(at);
            // Nobody is there any more when Meta tells it this late.
            if call.state == RINGING && at < now - RINGS_AT_MOST {
                over(call, at);
            }
        }
        CallSaid::Taken => {
            if !call.answered {
                call.answered = true;
                call.answered_at = Some(at);
            }
            if call.state == RINGING {
                call.state = TALKING.to_string();
            }
        }
        CallSaid::Declined => over(call, at),
        CallSaid::Ended { talked } => {
            if let Some((from, seconds)) = *talked {
                call.answered = true;
                call.answered_at = Some(from);
                call.missed = false;
                call.started_at = call.started_at.min(from);
                over(call, at);
                call.seconds = seconds.try_into().unwrap_or(i32::MAX);
            } else {
                over(call, at);
            }
        }
        CallSaid::Rings | CallSaid::Recorded { .. } | CallSaid::Written { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: i64 = 1_800_000_000;
    const BEGUN: CallSaid = CallSaid::Begun {
        sound: Some(String::new()),
    };
    const NOBODY: CallSaid = CallSaid::Ended { talked: None };
    const TALKED: CallSaid = CallSaid::Ended {
        talked: Some((AT + 5, 60)),
    };

    fn call(from_customer: bool, told: &[(CallSaid, i64)]) -> WhatsAppCall {
        let mut call = WhatsAppCall {
            from_customer,
            state: RINGING.to_string(),
            started_at: told[0].1,
            ..WhatsAppCall::default()
        };
        for (said, at) in told {
            hear(&mut call, said, *at, AT + 10);
        }
        call
    }

    #[test]
    fn what_is_over_never_rings_again() {
        let call = call(true, &[(NOBODY, AT + 40), (BEGUN, AT), (BEGUN, AT)]);
        assert!(call.state == ENDED && call.missed && !call.answered);
        assert_eq!((call.started_at, call.ended_at), (AT, Some(AT + 40)));
    }

    #[test]
    fn a_call_told_very_late_is_missed_at_once() {
        let call = call(true, &[(BEGUN, AT - 3_600)]);
        assert!(call.state == ENDED && call.missed);
    }

    #[test]
    fn a_missed_call_stays_settled_when_its_end_is_told_twice() {
        let mut call = call(true, &[(BEGUN, AT), (NOBODY, AT + 40)]);
        // Somebody called back.
        call.missed = false;
        hear(&mut call, &NOBODY, AT + 40, AT + 50);
        assert!(!call.missed);
    }

    #[test]
    fn who_took_it_can_be_told_after_its_end() {
        let call = call(
            false,
            &[(BEGUN, AT), (TALKED, AT + 65), (CallSaid::Taken, AT + 5)],
        );
        assert!(call.state == ENDED && call.answered);
        assert_eq!((call.seconds, call.answered_at), (60, Some(AT + 5)));
    }
}
