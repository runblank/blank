//! The mail calls. Only looking and disconnecting work until the mail is fetched and
//! served; the rest say plainly that no mail is connected.

use std::sync::Arc;

use blank_protocol::{Failure, Mailbox, Method, Nothing, call, code};
use serde_json::Value;

use crate::{
    mail_secrets,
    shared::{Caller, Shared},
};

/// Whether `method` is one of the mail calls.
pub(crate) fn is_call(method: &str) -> bool {
    [
        call::Mail::NAME,
        call::MailConnectGmail::NAME,
        call::MailOutlookBegin::NAME,
        call::MailOutlookFinish::NAME,
        call::MailDisconnect::NAME,
        call::MailThreads::NAME,
        call::MailThread::NAME,
        call::MailMarkRead::NAME,
        call::MailDelete::NAME,
        call::MailSend::NAME,
        call::MailAttachment::NAME,
    ]
    .contains(&method)
}

/// Answers one mail call.
pub(crate) async fn answer(
    shared: &Arc<Shared>,
    caller: Caller,
    method: &str,
    params: Value,
) -> Result<Value, Failure> {
    match method {
        name if name == call::Mail::NAME => {
            reply::<call::Mail, _, _>(params, |_: Nothing| async move { Ok(Mailbox::None) }).await
        }
        name if name == call::MailDisconnect::NAME => {
            reply::<call::MailDisconnect, _, _>(params, |_: Nothing| async move {
                disconnect(shared, &caller).await?;
                Ok(Nothing {})
            })
            .await
        }
        name if is_call(name) => Err(not_connected()),
        _ => Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        )),
    }
}

/// The failure for a mail call that needs a connected mailbox.
fn not_connected() -> Failure {
    Failure::new(code::FAILED, "Mail is not connected.")
}

/// Forgets the person's secret and takes their mailbox account, and so their mail, out of
/// Blank. The provider keeps its copy.
async fn disconnect(shared: &Shared, caller: &Caller) -> Result<(), Failure> {
    let Some(person) = caller.person.as_ref() else {
        return Err(not_open());
    };
    let db = person.database().ok_or_else(not_open)?;
    let login = person.login();
    if let Some(folder) = shared.folder() {
        mail_secrets::forget(folder, login).map_err(|error| {
            tracing::warn!(reason = %error, "the mail secret could not be forgotten");
            Failure::new(
                code::FAILED,
                "The mailbox could not be disconnected.".to_string(),
            )
        })?;
    }
    db.delete_mail_account(login).await.map_err(failed)?;
    Ok(())
}

/// The failure that says the workspace is not open.
fn not_open() -> Failure {
    Failure::new(code::NOT_OPEN, "The workspace is not open.".to_string())
}

/// The failure that says the server could not do what was asked, and why.
fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}

/// Reads what a call was asked with, runs it and writes down what it answers.
async fn reply<M, F, Fut>(params: Value, run: F) -> Result<Value, Failure>
where
    M: Method,
    F: FnOnce(M::Params) -> Fut,
    Fut: Future<Output = Result<M::Answer, Failure>>,
{
    let params = serde_json::from_value(params)
        .map_err(|error| Failure::new(code::INVALID_PARAMS, format!("{}: {error}", M::NAME)))?;
    let answer = run(params).await?;
    serde_json::to_value(answer).map_err(|error| Failure::new(code::FAILED, error.to_string()))
}
