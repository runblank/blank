//! The mail calls and the fetch that keeps each person's mailbox up to date.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use blank_db::Database;
use blank_protocol::{Failure, MailStanding, Mailbox, Method, Nothing, call, code};
use serde_json::Value;
use tokio::sync::watch;

use crate::{
    mail_secrets,
    shared::{Caller, Shared},
};

/// How each connected person's fetch stands, and how to stop it.
pub(crate) struct Runners {
    inner: Mutex<RunnerMap>,
}

struct RunnerMap {
    entries: HashMap<String, RunnerEntry>,
    next: u64,
}

struct RunnerEntry {
    generation: u64,
    stop: watch::Sender<bool>,
    task: Option<tokio::task::AbortHandle>,
}

impl Runners {
    /// A fresh set with no runners.
    pub(crate) fn new() -> Runners {
        Runners {
            inner: Mutex::new(RunnerMap {
                entries: HashMap::new(),
                next: 0,
            }),
        }
    }
}

fn stop_entry(mut entry: RunnerEntry) {
    let _ = entry.stop.send(true);
    if let Some(task) = entry.task.take() {
        task.abort();
    }
}

/// Starts a person's fetch, replacing an earlier one for them.
pub(crate) fn start_runner(shared: &Arc<Shared>, login: &str) {
    let Some(db) = shared.database() else {
        return;
    };
    let (generation, stop, old) = {
        let mut map = shared.mail.inner.lock().unwrap();
        let old = map.entries.remove(login);
        map.next = map.next.wrapping_add(1);
        let generation = map.next;
        let (sender, receiver) = watch::channel(false);
        map.entries.insert(
            login.to_string(),
            RunnerEntry {
                generation,
                stop: sender,
                task: None,
            },
        );
        (generation, receiver, old)
    };
    if let Some(old) = old {
        stop_entry(old);
    }
    let shared_for_task = shared.clone();
    let login_for_task = login.to_string();
    let handle = tokio::spawn(async move {
        run_runner(shared_for_task, login_for_task, generation, db, stop).await;
    });
    let abort = handle.abort_handle();
    let mut map = shared.mail.inner.lock().unwrap();
    if let Some(entry) = map.entries.get_mut(login)
        && entry.generation == generation
    {
        entry.task = Some(abort);
    } else {
        abort.abort();
    }
}

/// Starts every connected person's fetch when the workspace opens.
pub(crate) async fn start_on_open(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    loop {
        if shared.database().is_some() {
            break;
        }
        if watch.changed().await.is_err() {
            return;
        }
    }
    let Some(db) = shared.database() else {
        return;
    };
    match db.mail_accounts().await {
        Ok(accounts) => {
            for account in accounts {
                start_runner(&shared, &account.person);
            }
        }
        Err(error) => {
            tracing::warn!(
                reason = %format!("{error:#}"),
                "the mail accounts could not be read at start"
            );
        }
    }
}

/// One person's fetch. The workspace is open and the person has a mailbox.
async fn run_runner(
    _shared: Arc<Shared>,
    _login: String,
    _generation: u64,
    _db: Database,
    _stop: watch::Receiver<bool>,
) {
}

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
