//! Actions with a time: what the Scheduled page asks for.

use std::sync::Arc;

use blank_protocol::{
    Decided, Decision, Failure, Method, Reschedule, ScheduledFound, ScheduledOf, ScheduledRows,
    call, code,
};
use serde_json::Value;

use crate::{
    calls::{open, reply},
    shared::{Caller, Shared},
};

/// Whether this is a call about actions with a time.
pub(crate) fn is_call(method: &str) -> bool {
    [call::Scheduled::NAME, call::ScheduledAction::NAME].contains(&method) || changes(method)
}

/// Whether this call changes what happens, and when.
pub(crate) fn changes(method: &str) -> bool {
    [
        call::Reschedule::NAME,
        call::RunNow::NAME,
        call::StopAction::NAME,
        call::PutBack::NAME,
    ]
    .contains(&method)
}

/// Answers one call about actions with a time, as the person who asks.
pub(crate) async fn answer(
    _shared: &Arc<Shared>,
    caller: Caller,
    method: &str,
    params: Value,
) -> Result<Value, Failure> {
    let _db = open(&caller)?;
    match method {
        call::Scheduled::NAME => {
            reply::<call::Scheduled, _, _>(params, |_: ScheduledOf| async move {
                Ok(ScheduledRows::default())
            })
            .await
        }
        call::ScheduledAction::NAME => {
            reply::<call::ScheduledAction, _, _>(params, |_: Decision| async move {
                Ok(ScheduledFound { action: None })
            })
            .await
        }
        call::Reschedule::NAME => {
            reply::<call::Reschedule, _, _>(params, |asked: Reschedule| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        call::RunNow::NAME => {
            reply::<call::RunNow, _, _>(params, |asked: Decision| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        call::StopAction::NAME => {
            reply::<call::StopAction, _, _>(params, |asked: Decision| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        call::PutBack::NAME => {
            reply::<call::PutBack, _, _>(params, |asked: Decision| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        _ => Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        )),
    }
}

/// The answer about a row this person doesn't have.
fn not_there(id: i64) -> Decided {
    Decided {
        done: false,
        refusal: Some(format!("There is no row with number {id}.")),
        at: None,
    }
}
