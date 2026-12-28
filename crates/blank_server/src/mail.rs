//! The mail calls and the fetch that keeps each person's mailbox up to date.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
};

use blank_db::{Database, MailAccount, MailKind as DbMailKind};
use blank_mail::Provider;
use blank_protocol::{
    Failure, MailKind as ProtocolMailKind, MailStanding, Mailbox, Method, Nothing, Notice, call,
    code,
};
use serde_json::Value;
use tokio::sync::watch;

use crate::{
    mail_secrets::{self, MailSecret},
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
    standing: MailStanding,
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

    /// How a person's mailbox stands, when they have a runner.
    pub(crate) fn standing(&self, login: &str) -> Option<MailStanding> {
        self.inner
            .lock()
            .unwrap()
            .entries
            .get(login)
            .map(|entry| entry.standing.clone())
    }

    /// Keeps `standing` for the runner of this generation, and says whether it changed.
    fn set_standing(&self, login: &str, generation: u64, standing: MailStanding) -> bool {
        let mut map = self.inner.lock().unwrap();
        let Some(entry) = map.entries.get_mut(login) else {
            return false;
        };
        if entry.generation != generation {
            return false;
        }
        let changed = entry.standing != standing;
        entry.standing = standing;
        changed
    }

    /// Stops a person's runner.
    pub(crate) fn stop(&self, login: &str) {
        let entry = self.inner.lock().unwrap().entries.remove(login);
        if let Some(entry) = entry {
            stop_entry(entry);
        }
    }

    /// Stops every runner, as the server ends or the workspace closes or is packed.
    pub(crate) fn stop_all(&self) {
        let entries: Vec<RunnerEntry> = self
            .inner
            .lock()
            .unwrap()
            .entries
            .drain()
            .map(|(_, entry)| entry)
            .collect();
        for entry in entries {
            stop_entry(entry);
        }
    }

    /// Forgets a runner that ended because its person has no mailbox.
    fn forget(&self, login: &str, generation: u64) {
        let mut map = self.inner.lock().unwrap();
        if map
            .entries
            .get(login)
            .is_some_and(|entry| entry.generation == generation)
        {
            map.entries.remove(login);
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
                standing: MailStanding::Fetching {
                    fetched: 0,
                    total: None,
                },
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

/// Builds the provider that talks to a mailbox from the secret kept for it.
fn make_provider(
    _folder: Option<&Path>,
    _account: &MailAccount,
    _secret: &MailSecret,
) -> Option<Box<dyn Provider>> {
    None
}

fn protocol_kind(kind: DbMailKind) -> ProtocolMailKind {
    match kind {
        DbMailKind::Gmail => ProtocolMailKind::Gmail,
        DbMailKind::Outlook => ProtocolMailKind::Outlook,
    }
}

/// Keeps how a runner's mailbox stands and tells the person's own windows.
async fn publish_standing(
    shared: &Shared,
    login: &str,
    generation: u64,
    db: &Database,
    account: &MailAccount,
    standing: MailStanding,
    force: bool,
) {
    let changed = shared.mail.set_standing(login, generation, standing);
    if changed || force {
        tell_mail(shared, login, db, account).await;
    }
}

/// Tells the person's own windows how their mailbox stands now.
async fn tell_mail(shared: &Shared, login: &str, db: &Database, account: &MailAccount) {
    let people: Vec<_> = shared
        .live_people()
        .into_iter()
        .filter(|person| person.login() == login)
        .collect();
    if people.is_empty() {
        return;
    }
    let standing = shared
        .mail
        .standing(login)
        .unwrap_or(MailStanding::Connected);
    let unread = db.mail_unread_count(login).await.unwrap_or_else(|error| {
        tracing::warn!(
            reason = %format!("{error:#}"),
            "the unread count of a mailbox could not be read"
        );
        0
    });
    let mailbox = Mailbox::Connected {
        kind: protocol_kind(account.kind),
        address: account.address.clone(),
        unread,
        standing,
    };
    for person in people {
        person.tell(Notice::Mail(Box::new(mailbox.clone())));
    }
}

#[allow(dead_code)]
fn db_folder(folder: ProviderFolder) -> DbMailFolder {
    match folder {
        ProviderFolder::Inbox => DbMailFolder::Inbox,
        ProviderFolder::Sent => DbMailFolder::Sent,
        ProviderFolder::Archive => DbMailFolder::Archive,
    }
}

#[allow(dead_code)]
fn db_party(party: ProviderParty) -> DbMailParty {
    DbMailParty {
        name: party.name,
        address: party.address,
    }
}

#[allow(dead_code)]
fn new_attachment(attachment: Attachment) -> NewAttachment {
    NewAttachment {
        name: attachment.name,
        mime_type: attachment.mime_type,
        size: attachment.size,
        provider: attachment.fetch.0,
    }
}

#[allow(dead_code)]
fn new_mail(email: Email) -> NewMail {
    let fingerprint = email.fingerprint();
    NewMail {
        provider_id: email.provider_id,
        provider_thread_id: email.provider_thread_id,
        message_id: email.message_id,
        in_reply_to: email.in_reply_to,
        references: email.references,
        folder: db_folder(email.folder),
        from: db_party(email.from),
        to: email.to.into_iter().map(db_party).collect(),
        cc: email.cc.into_iter().map(db_party).collect(),
        bcc: email.bcc.into_iter().map(db_party).collect(),
        subject: email.subject,
        text: email.text,
        time: email.time,
        read: email.read,
        fingerprint,
        attachments: email.attachments.into_iter().map(new_attachment).collect(),
    }
}

#[allow(dead_code)]
fn new_batch(batch: Batch) -> NewMailBatch {
    NewMailBatch {
        emails: batch.emails.into_iter().map(new_mail).collect(),
        gone: batch.gone,
        place: batch.place.0,
    }
}

/// One person's fetch. The workspace is open and the person has a mailbox.
async fn run_runner(
    shared: Arc<Shared>,
    login: String,
    generation: u64,
    db: Database,
    stop: watch::Receiver<bool>,
) {
    if *stop.borrow() {
        return;
    }
    let account = match db.mail_account(&login).await {
        Ok(Some(account)) => account,
        Ok(None) => {
            shared.mail.forget(&login, generation);
            return;
        }
        Err(error) => {
            tracing::warn!(
                reason = %format!("{error:#}"),
                "a mail account could not be read"
            );
            return;
        }
    };
    let secret = shared
        .folder()
        .and_then(|folder| mail_secrets::read(folder, &login));
    let Some(secret) = secret else {
        publish_standing(
            &shared,
            &login,
            generation,
            &db,
            &account,
            MailStanding::Refused,
            false,
        )
        .await;
        return;
    };
    let Some(provider) = make_provider(shared.folder(), &account, &secret) else {
        tracing::warn!(login = %login, "no provider is ready for this mailbox");
        publish_standing(
            &shared,
            &login,
            generation,
            &db,
            &account,
            MailStanding::Refused,
            false,
        )
        .await;
        return;
    };
    let _ = provider;
    publish_standing(
        &shared,
        &login,
        generation,
        &db,
        &account,
        MailStanding::Connected,
        true,
    )
    .await;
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
