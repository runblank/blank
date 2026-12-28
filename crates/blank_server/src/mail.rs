//! The mail calls and the fetch that keeps each person's mailbox up to date.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use blank_db::{
    Database, MailAccount, MailAttachment as DbAttachment, MailFolder as DbMailFolder,
    MailKind as DbMailKind, MailMessage as DbMessage, MailParty as DbMailParty,
    MailThreadFound as DbThreadFound, MailThreadLine as DbThreadLine,
    MailThreadPage as DbThreadPage, NewAttachment, NewMail, NewMailBatch,
};
use blank_mail::{
    Attachment, Batch, Email, Error as MailError, Folder as ProviderFolder, Party as ProviderParty,
    Place, Provider,
};
use blank_mail::{Outgoing, OutgoingAttachment};
use blank_protocol::{
    Failure, GmailConnect, MOST_ATTACHMENT_BYTES, MailAiAddressOf,
    MailAttachment as ProtocolAttachment, MailAttachmentFile, MailAttachmentOf, MailBesideOf,
    MailConnect, MailConnectFailure, MailDeleteOf, MailFolder as ProtocolMailFolder,
    MailKind as ProtocolMailKind, MailMarkReadOf, MailMessage as ProtocolMessage,
    MailOfAddressesOf, MailParty as ProtocolParty, MailReadByAiOf, MailSendOf, MailSent,
    MailStanding, MailThreadFound, MailThreadLine, MailThreadOf, MailThreadPage, MailThreadsOf,
    MailUrl, Mailbox, Method, Nothing, Notice, OutlookBegin, OutlookFinish, call, code,
};
use rand::{RngExt, distr::Alphanumeric};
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

    /// Marks a person's runner as refused after a provider call was refused, and says
    /// whether it changed.
    pub(crate) fn set_refused(&self, login: &str) -> bool {
        let mut map = self.inner.lock().unwrap();
        let Some(entry) = map.entries.get_mut(login) else {
            return false;
        };
        let changed = entry.standing != MailStanding::Refused;
        entry.standing = MailStanding::Refused;
        changed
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
    start_all(&shared).await;
}

/// Starts the fetch of every person who has a connected mailbox.
pub(crate) async fn start_all(shared: &Arc<Shared>) {
    let Some(db) = shared.database() else {
        return;
    };
    match db.mail_accounts().await {
        Ok(accounts) => {
            for account in accounts {
                start_runner(shared, &account.person);
            }
        }
        Err(error) => {
            tracing::warn!(
                reason = %format!("{error:#}"),
                "the mail accounts could not be read"
            );
        }
    }
}

/// Builds the provider that talks to a mailbox from the secret kept for it.
fn make_provider(
    folder: Option<&Path>,
    account: &MailAccount,
    secret: &MailSecret,
) -> Option<Box<dyn Provider>> {
    match (account.kind, secret) {
        (DbMailKind::Gmail, MailSecret::Gmail { password }) => {
            let gmail = blank_mail::gmail::Gmail::new(&account.address, password);
            Some(Box::new(gmail))
        }
        (DbMailKind::Outlook, MailSecret::Outlook { refresh }) => {
            let folder = folder?.to_path_buf();
            let login = account.person.clone();
            let last = Arc::new(Mutex::new(refresh.clone()));
            let keep = move |token: &str| {
                let mut last = last.lock().unwrap();
                let current = mail_secrets::read(&folder, &login);
                let same = matches!(
                    current,
                    Some(MailSecret::Outlook { refresh }) if refresh == *last
                );
                if !same {
                    return;
                }
                let next = MailSecret::Outlook {
                    refresh: token.to_string(),
                };
                match mail_secrets::keep(&folder, &login, &next) {
                    Ok(()) => *last = token.to_string(),
                    Err(error) => {
                        tracing::warn!(reason = %error, "a new Outlook refresh token could not be kept");
                    }
                }
            };
            let outlook = blank_mail::outlook::Outlook::new(refresh.clone(), keep);
            Some(Box::new(outlook))
        }
        _ => None,
    }
}

fn protocol_kind(kind: DbMailKind) -> ProtocolMailKind {
    match kind {
        DbMailKind::Gmail => ProtocolMailKind::Gmail,
        DbMailKind::Outlook => ProtocolMailKind::Outlook,
    }
}

fn protocol_folder(folder: DbMailFolder) -> ProtocolMailFolder {
    match folder {
        DbMailFolder::Inbox => ProtocolMailFolder::Inbox,
        DbMailFolder::Sent => ProtocolMailFolder::Sent,
        DbMailFolder::Archive => ProtocolMailFolder::Archive,
    }
}

fn db_folder(folder: ProtocolMailFolder) -> DbMailFolder {
    match folder {
        ProtocolMailFolder::Inbox => DbMailFolder::Inbox,
        ProtocolMailFolder::Sent => DbMailFolder::Sent,
        ProtocolMailFolder::Archive => DbMailFolder::Archive,
    }
}

fn protocol_party(party: DbMailParty) -> ProtocolParty {
    ProtocolParty {
        name: party.name,
        address: party.address,
    }
}

fn protocol_parties(parties: Vec<DbMailParty>) -> Vec<ProtocolParty> {
    parties.into_iter().map(protocol_party).collect()
}

fn protocol_attachment(attachment: DbAttachment) -> ProtocolAttachment {
    ProtocolAttachment {
        id: attachment.id,
        name: attachment.name,
        mime_type: attachment.mime_type,
        size: attachment.size,
    }
}

fn protocol_message(message: DbMessage) -> ProtocolMessage {
    ProtocolMessage {
        id: message.id,
        folder: protocol_folder(message.folder),
        from: protocol_party(message.from),
        to: protocol_parties(message.to),
        cc: protocol_parties(message.cc),
        bcc: protocol_parties(message.bcc),
        subject: message.subject,
        text: message.text,
        time: message.time,
        read: message.read,
        attachments: message
            .attachments
            .into_iter()
            .map(protocol_attachment)
            .collect(),
    }
}

fn thread_line(line: DbThreadLine) -> MailThreadLine {
    MailThreadLine {
        id: line.id,
        people: protocol_parties(line.people),
        subject: line.subject,
        preview: line.preview,
        time: line.time,
        unread: line.unread,
        count: line.count,
        attachments: line.attachments,
    }
}

fn thread_page(page: DbThreadPage) -> MailThreadPage {
    MailThreadPage {
        threads: page.threads.into_iter().map(thread_line).collect(),
        total: page.total,
    }
}

fn thread_found(found: DbThreadFound) -> MailThreadFound {
    MailThreadFound {
        id: found.id,
        subject: found.subject,
        people: protocol_parties(found.people),
        messages: found.messages.into_iter().map(protocol_message).collect(),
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

/// How long a provider may wait for a change before Blank looks at the mailbox again.
const WAIT_STEP: Duration = Duration::from_secs(5 * 60);

/// How long to wait before trying an unreachable mailbox again.
const INITIAL_BACKOFF: Duration = Duration::from_secs(5);

/// The longest wait between tries while a mailbox is unreachable.
const MAX_BACKOFF: Duration = Duration::from_secs(240);

/// The most often a person's windows are told that their mailbox changed.
const NOTICE_EVERY: Duration = Duration::from_secs(1);

/// How a fetch pass ended.
enum PassEnd {
    Synced,
    Refused,
    Offline,
    Stopped,
}

enum OfflineWake {
    Stopped,
    Slept,
    Woke,
}

struct FetchState {
    place: Option<Place>,
    resync: bool,
    fetched: u64,
    total: Option<u64>,
}

/// One person's mailbox fetch.
struct Runner {
    shared: Arc<Shared>,
    login: String,
    generation: u64,
    db: Database,
    account: MailAccount,
    provider: Box<dyn Provider>,
    stop: watch::Receiver<bool>,
    state: FetchState,
}

impl Runner {
    async fn publish(&self, standing: MailStanding, force: bool) {
        publish_standing(
            &self.shared,
            &self.login,
            self.generation,
            &self.db,
            &self.account,
            standing,
            force,
        )
        .await;
    }

    async fn begin_resync(&mut self) -> bool {
        match self.db.begin_mail_resync(&self.login).await {
            Ok(()) => {
                self.state.resync = true;
                self.state.place = None;
                self.state.fetched = 0;
                self.state.total = None;
                true
            }
            Err(error) => {
                tracing::warn!(
                    reason = %format!("{error:#}"),
                    "a full mail pass could not begin"
                );
                false
            }
        }
    }

    /// Fetches batches until one says no more waits, or the provider cannot be reached
    /// or refused the sign-in.
    async fn fetch_pass(&mut self) -> PassEnd {
        let mut dirty = false;
        let mut last_notice = Instant::now() - NOTICE_EVERY;
        let mut announced = false;
        loop {
            if *self.stop.borrow() {
                return PassEnd::Stopped;
            }
            if !announced && (self.state.resync || self.state.place.is_none()) {
                let standing = MailStanding::Fetching {
                    fetched: self.state.fetched,
                    total: self.state.total,
                };
                self.publish(standing, false).await;
                announced = true;
                last_notice = Instant::now();
            }
            let result = tokio::select! {
                _ = self.stop.changed() => return PassEnd::Stopped,
                result = self.provider.changes(self.state.place.as_ref()) => result,
            };
            match result {
                Ok(batch) => {
                    if let Some(total) = batch.total {
                        self.state.total = Some(total);
                    }
                    let count = batch.emails.len() as u64;
                    let more = batch.more;
                    let place = batch.place.clone();
                    let db_batch = new_batch(batch);
                    let outcome = match self.db.store_mail_batch(&self.login, db_batch).await {
                        Ok(outcome) => outcome,
                        Err(error) => {
                            tracing::warn!(
                                reason = %format!("{error:#}"),
                                "a mail batch could not be kept"
                            );
                            return PassEnd::Offline;
                        }
                    };
                    if outcome.changed {
                        dirty = true;
                    }
                    if outcome.stored > 0 {
                        self.shared.mail_readings.wake();
                    }
                    self.state.fetched = self.state.fetched.saturating_add(count);
                    self.state.place = Some(place);
                    if !more {
                        if self.state.resync {
                            match self
                                .db
                                .finish_mail_resync(&self.login, blank_mail::NEWEST)
                                .await
                            {
                                Ok(changed) => dirty |= changed,
                                Err(error) => {
                                    tracing::warn!(
                                        reason = %format!("{error:#}"),
                                        "a full mail pass could not end"
                                    );
                                    return PassEnd::Offline;
                                }
                            }
                            self.state.resync = false;
                        }
                        self.publish(MailStanding::Connected, dirty).await;
                        return PassEnd::Synced;
                    }
                    let standing = MailStanding::Fetching {
                        fetched: self.state.fetched,
                        total: self.state.total,
                    };
                    let changed =
                        self.shared
                            .mail
                            .set_standing(&self.login, self.generation, standing);
                    let now = Instant::now();
                    if (changed || dirty) && now.duration_since(last_notice) >= NOTICE_EVERY {
                        tell_mail(&self.shared, &self.login, &self.db, &self.account).await;
                        last_notice = now;
                        dirty = false;
                    }
                }
                Err(MailError::PlaceTooOld) => {
                    if !self.begin_resync().await {
                        return PassEnd::Offline;
                    }
                    announced = false;
                }
                Err(MailError::Refused) => return PassEnd::Refused,
                Err(MailError::MaybeSent) => return PassEnd::Offline,
                Err(MailError::Unreachable) => return PassEnd::Offline,
                Err(MailError::Other(why)) => {
                    tracing::warn!(reason = %why, "a mailbox fetch failed");
                    return PassEnd::Offline;
                }
            }
        }
    }

    /// Waits a while before trying an unreachable mailbox again, and sooner if the computer
    /// woke from sleep.
    async fn wait_offline(&mut self, wait: Duration) -> OfflineWake {
        let wall_start = SystemTime::now();
        let mono_start = Instant::now();
        let deadline = mono_start + wait;
        loop {
            if *self.stop.borrow() {
                return OfflineWake::Stopped;
            }
            let now = Instant::now();
            if now >= deadline {
                return OfflineWake::Slept;
            }
            let step = (deadline - now).min(Duration::from_secs(5));
            tokio::select! {
                _ = self.stop.changed() => return OfflineWake::Stopped,
                _ = tokio::time::sleep(step) => {}
            }
            let mono_elapsed = Instant::now().duration_since(mono_start);
            if let Ok(wall_elapsed) = wall_start.elapsed()
                && wall_elapsed > mono_elapsed + Duration::from_secs(30)
            {
                return OfflineWake::Woke;
            }
        }
    }

    async fn sleep_backoff(&mut self, backoff: &mut Duration) -> bool {
        match self.wait_offline(*backoff).await {
            OfflineWake::Stopped => false,
            OfflineWake::Woke => {
                *backoff = INITIAL_BACKOFF;
                true
            }
            OfflineWake::Slept => {
                *backoff = (*backoff * 2).min(MAX_BACKOFF);
                true
            }
        }
    }

    async fn run(mut self) {
        let mut backoff = INITIAL_BACKOFF;
        let mut fetch_now = true;
        loop {
            if *self.stop.borrow() {
                return;
            }
            if fetch_now {
                match self.fetch_pass().await {
                    PassEnd::Stopped => return,
                    PassEnd::Refused => {
                        self.publish(MailStanding::Refused, false).await;
                        return;
                    }
                    PassEnd::Offline => {
                        self.publish(MailStanding::Offline, false).await;
                        if !self.sleep_backoff(&mut backoff).await {
                            return;
                        }
                    }
                    PassEnd::Synced => {
                        backoff = INITIAL_BACKOFF;
                        fetch_now = false;
                    }
                }
            } else {
                let waited = tokio::select! {
                    _ = self.stop.changed() => return,
                    result = self.provider.wait(WAIT_STEP) => result,
                };
                match waited {
                    Ok(()) => fetch_now = true,
                    Err(MailError::Refused) => {
                        self.publish(MailStanding::Refused, false).await;
                        return;
                    }
                    Err(MailError::PlaceTooOld) => {
                        if self.begin_resync().await {
                            fetch_now = true;
                        } else {
                            self.publish(MailStanding::Offline, false).await;
                            if !self.sleep_backoff(&mut backoff).await {
                                return;
                            }
                            fetch_now = true;
                        }
                    }
                    Err(error) => {
                        if let MailError::Other(why) = &error {
                            tracing::warn!(reason = %why, "a mailbox wait failed");
                        }
                        self.publish(MailStanding::Offline, false).await;
                        if !self.sleep_backoff(&mut backoff).await {
                            return;
                        }
                        fetch_now = true;
                    }
                }
            }
        }
    }
}

fn folder_from_provider(folder: ProviderFolder) -> DbMailFolder {
    match folder {
        ProviderFolder::Inbox => DbMailFolder::Inbox,
        ProviderFolder::Sent => DbMailFolder::Sent,
        ProviderFolder::Archive => DbMailFolder::Archive,
    }
}

fn db_party(party: ProviderParty) -> DbMailParty {
    DbMailParty {
        name: party.name,
        address: party.address,
    }
}

fn new_attachment(attachment: Attachment) -> NewAttachment {
    NewAttachment {
        name: attachment.name,
        mime_type: attachment.mime_type,
        size: attachment.size,
        provider: attachment.fetch.0,
    }
}

fn new_mail(email: Email) -> NewMail {
    let fingerprint = email.fingerprint();
    NewMail {
        provider_id: email.provider_id,
        provider_thread_id: email.provider_thread_id,
        message_id: email.message_id,
        in_reply_to: email.in_reply_to,
        references: email.references,
        folder: folder_from_provider(email.folder),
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
    // The count goes on from the emails an earlier run already got.
    let fetched = if account.resync {
        0
    } else {
        db.mail_message_count(&login).await.unwrap_or(0)
    };
    let state = FetchState {
        place: if account.place.is_null() {
            None
        } else {
            Some(Place(account.place.clone()))
        },
        resync: account.resync,
        fetched,
        total: None,
    };
    Runner {
        shared,
        login,
        generation,
        db,
        account,
        provider,
        stop,
        state,
    }
    .run()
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
        call::MailBeside::NAME,
        call::MailReadByAi::NAME,
        call::MailOfAddresses::NAME,
        call::MailAiAddress::NAME,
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
            reply::<call::Mail, _, _>(params, |_: Nothing| async move {
                mailbox(shared, &caller).await
            })
            .await
        }
        name if name == call::MailConnectGmail::NAME => {
            reply::<call::MailConnectGmail, _, _>(params, |asked: GmailConnect| async move {
                connect_gmail(shared, &caller, asked).await
            })
            .await
        }
        name if name == call::MailOutlookBegin::NAME => {
            reply::<call::MailOutlookBegin, _, _>(params, |asked: OutlookBegin| async move {
                connect_outlook_begin(&caller, asked).await
            })
            .await
        }
        name if name == call::MailOutlookFinish::NAME => {
            reply::<call::MailOutlookFinish, _, _>(params, |asked: OutlookFinish| async move {
                connect_outlook_finish(shared, &caller, asked).await
            })
            .await
        }
        name if name == call::MailDisconnect::NAME => {
            reply::<call::MailDisconnect, _, _>(params, |_: Nothing| async move {
                disconnect(shared, &caller).await?;
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::MailThreads::NAME => {
            reply::<call::MailThreads, _, _>(params, |asked: MailThreadsOf| async move {
                let (person, db) = mail_person(&caller)?;
                let login = person.login();
                if db.mail_account(login).await.map_err(failed)?.is_none() {
                    return Err(not_connected());
                }
                let page = db
                    .mail_threads(
                        login,
                        db_folder(asked.folder),
                        &asked.search,
                        asked.offset,
                        asked.limit,
                    )
                    .await
                    .map_err(failed)?;
                Ok(thread_page(page))
            })
            .await
        }
        name if name == call::MailThread::NAME => {
            reply::<call::MailThread, _, _>(params, |asked: MailThreadOf| async move {
                let (person, db) = mail_person(&caller)?;
                let login = person.login();
                if db.mail_account(login).await.map_err(failed)?.is_none() {
                    return Err(not_connected());
                }
                let found = db
                    .mail_thread(login, asked.thread)
                    .await
                    .map_err(failed)?
                    .ok_or_else(|| {
                        Failure::new(code::FAILED, "There is no such thread.".to_string())
                    })?;
                Ok(thread_found(found))
            })
            .await
        }
        name if name == call::MailMarkRead::NAME => {
            reply::<call::MailMarkRead, _, _>(params, |asked: MailMarkReadOf| async move {
                let (person, db) = mail_person(&caller)?;
                let login = person.login().to_string();
                let (account, provider) = provider_of(shared, &db, &login).await?;
                let ids = db
                    .mail_message_provider_ids(&login, asked.threads.clone())
                    .await
                    .map_err(failed)?;
                if !ids.is_empty() {
                    if let Err(error) = provider.mark_read(&ids, asked.read).await {
                        return Err(provider_failure(shared, &login, &db, &account, error).await);
                    }
                    db.mail_mark_read(&login, asked.threads, asked.read)
                        .await
                        .map_err(failed)?;
                    tell_mail(shared, &login, &db, &account).await;
                }
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::MailDelete::NAME => {
            reply::<call::MailDelete, _, _>(params, |asked: MailDeleteOf| async move {
                let (person, db) = mail_person(&caller)?;
                let login = person.login().to_string();
                let (account, provider) = provider_of(shared, &db, &login).await?;
                let ids = db
                    .mail_message_provider_ids(&login, asked.threads.clone())
                    .await
                    .map_err(failed)?;
                if !ids.is_empty() {
                    if let Err(error) = provider.trash(&ids).await {
                        return Err(provider_failure(shared, &login, &db, &account, error).await);
                    }
                    db.mail_delete(&login, asked.threads)
                        .await
                        .map_err(failed)?;
                    tell_mail(shared, &login, &db, &account).await;
                }
                Ok(Nothing {})
            })
            .await
        }
        name if name == call::MailAttachment::NAME => {
            reply::<call::MailAttachment, _, _>(params, |asked: MailAttachmentOf| async move {
                let (person, db) = mail_person(&caller)?;
                let login = person.login().to_string();
                let (account, provider) = provider_of(shared, &db, &login).await?;
                let source = db
                    .mail_attachment_source(&login, asked.attachment)
                    .await
                    .map_err(failed)?
                    .ok_or_else(|| {
                        Failure::new(code::FAILED, "There is no such attachment.".to_string())
                    })?;
                let bytes = match provider.attachment(&Place(source.provider)).await {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        return Err(provider_failure(shared, &login, &db, &account, error).await);
                    }
                };
                Ok(MailAttachmentFile {
                    name: source.name,
                    mime_type: source.mime_type,
                    bytes: STANDARD.encode(bytes),
                })
            })
            .await
        }
        name if name == call::MailBeside::NAME => {
            reply::<call::MailBeside, _, _>(params, |asked: MailBesideOf| async move {
                let (person, db) = mail_person(&caller)?;
                crate::mail_readings::beside(&db, person.login(), asked.thread).await
            })
            .await
        }
        name if name == call::MailReadByAi::NAME => {
            reply::<call::MailReadByAi, _, _>(params, |asked: MailReadByAiOf| async move {
                let (person, db) = mail_person(&caller)?;
                crate::mail_readings::read_by_ai(shared, &db, person.login(), asked).await
            })
            .await
        }
        name if name == call::MailOfAddresses::NAME => {
            reply::<call::MailOfAddresses, _, _>(params, |asked: MailOfAddressesOf| async move {
                let (person, db) = mail_person(&caller)?;
                crate::mail_readings::of_addresses(&db, person.login(), asked).await
            })
            .await
        }
        name if name == call::MailAiAddress::NAME => {
            reply::<call::MailAiAddress, _, _>(params, |asked: MailAiAddressOf| async move {
                let (person, db) = mail_person(&caller)?;
                crate::mail_readings::ai_address(shared, &db, person.login(), asked).await
            })
            .await
        }
        name if name == call::MailSend::NAME => {
            reply::<call::MailSend, _, _>(params, |asked: MailSendOf| async move {
                send_mail(shared, &caller, asked).await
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

/// The person making a mail call and the database open as them.
fn mail_person(caller: &Caller) -> Result<(Arc<crate::person::Person>, Database), Failure> {
    let person = caller.person.clone().ok_or_else(not_open)?;
    let db = person.database().ok_or_else(not_open)?;
    Ok((person, db))
}

/// How the person's mailbox stands now.
async fn mailbox(shared: &Shared, caller: &Caller) -> Result<Mailbox, Failure> {
    let (person, db) = mail_person(caller)?;
    let login = person.login();
    let Some(account) = db.mail_account(login).await.map_err(failed)? else {
        return Ok(Mailbox::None);
    };
    let standing = shared
        .mail
        .standing(login)
        .unwrap_or(MailStanding::Connected);
    let unread = db.mail_unread_count(login).await.map_err(failed)?;
    Ok(Mailbox::Connected {
        kind: protocol_kind(account.kind),
        address: account.address,
        unread,
        standing,
    })
}

/// Connects a Gmail mailbox after checking its app password with the provider.
async fn connect_gmail(
    shared: &Arc<Shared>,
    caller: &Caller,
    asked: GmailConnect,
) -> Result<MailConnect, Failure> {
    let (person, db) = mail_person(caller)?;
    let login = person.login().to_string();
    let address = asked.address.trim().to_lowercase();
    let account = MailAccount {
        person: login.clone(),
        kind: DbMailKind::Gmail,
        address: address.clone(),
        place: Value::Null,
        pass: 1,
        resync: false,
        connected_at: 0,
    };
    let secret = MailSecret::Gmail {
        password: asked.password,
    };
    let Some(provider) = make_provider(shared.folder(), &account, &secret) else {
        return Err(not_connected());
    };
    if let Err(error) = provider.check().await {
        let why = match error {
            MailError::Refused => MailConnectFailure::WrongPassword,
            MailError::Unreachable => MailConnectFailure::NotReached,
            MailError::PlaceTooOld | MailError::MaybeSent | MailError::Other(_) => {
                MailConnectFailure::Other
            }
        };
        return Ok(MailConnect::Failed { why });
    }
    finish_connect(shared, &db, &login, DbMailKind::Gmail, &address, &secret).await
}

/// Keeps a checked mailbox's secret and account, starts its fetch and answers how it
/// stands.
async fn finish_connect(
    shared: &Arc<Shared>,
    db: &Database,
    login: &str,
    kind: DbMailKind,
    address: &str,
    secret: &MailSecret,
) -> Result<MailConnect, Failure> {
    shared.mail.stop(login);
    let folder = shared.folder().ok_or_else(not_open)?;
    mail_secrets::keep(folder, login, secret).map_err(|error| {
        tracing::warn!(reason = %error, "a mail secret could not be kept");
        Failure::new(
            code::FAILED,
            "The mailbox could not be connected.".to_string(),
        )
    })?;
    let account = db
        .set_mail_account(login, kind, address, Value::Null)
        .await
        .map_err(failed)?;
    start_runner(shared, login);
    let standing = shared
        .mail
        .standing(login)
        .unwrap_or(MailStanding::Fetching {
            fetched: 0,
            total: None,
        });
    let unread = db.mail_unread_count(login).await.map_err(failed)?;
    Ok(MailConnect::Connected {
        mailbox: Mailbox::Connected {
            kind: protocol_kind(account.kind),
            address: account.address,
            unread,
            standing,
        },
    })
}

/// Begins connecting an Outlook mailbox, answering where the browser should go.
async fn connect_outlook_begin(caller: &Caller, asked: OutlookBegin) -> Result<MailUrl, Failure> {
    let (person, _db) = mail_person(caller)?;
    let url = crate::mail_outlook::begin(person.login(), &asked.redirect)
        .await
        .map_err(|why| {
            tracing::warn!(?why, "an Outlook sign-in could not begin");
            Failure::new(
                code::FAILED,
                "The mailbox could not be connected.".to_string(),
            )
        })?;
    Ok(MailUrl { url })
}

/// Ends connecting an Outlook mailbox after the browser came back.
async fn connect_outlook_finish(
    shared: &Arc<Shared>,
    caller: &Caller,
    asked: OutlookFinish,
) -> Result<MailConnect, Failure> {
    let (person, db) = mail_person(caller)?;
    let login = person.login().to_string();
    let connected = match crate::mail_outlook::finish(&login, &asked.state, &asked.code).await {
        Ok(connected) => connected,
        Err(why) => return Ok(MailConnect::Failed { why }),
    };
    let address = connected.address.trim().to_lowercase();
    let secret = MailSecret::Outlook {
        refresh: connected.refresh,
    };
    finish_connect(shared, &db, &login, DbMailKind::Outlook, &address, &secret).await
}

/// The failure for a mail call that needs a connected mailbox.
fn not_connected() -> Failure {
    Failure::new(code::FAILED, "Mail is not connected.")
}

/// Forgets the person's secret and takes their mailbox account, and so their mail, out of
/// Blank. The provider keeps its copy.
async fn disconnect(shared: &Shared, caller: &Caller) -> Result<(), Failure> {
    let (person, db) = mail_person(caller)?;
    let login = person.login();
    shared.mail.stop(login);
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
    for person in shared.live_people() {
        if person.login() == login {
            person.tell(Notice::Mail(Box::new(Mailbox::None)));
        }
    }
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

/// Sends an email after checking it and building its headers, then keeps it in its thread.
async fn send_mail(
    shared: &Arc<Shared>,
    caller: &Caller,
    asked: MailSendOf,
) -> Result<MailSent, Failure> {
    if asked.reply_to.is_some() && asked.forward.is_some() {
        return Err(Failure::new(
            code::INVALID_PARAMS,
            "An email cannot reply to and forward another email at once.".to_string(),
        ));
    }
    let to = checked_parties(asked.to)?;
    let cc = checked_parties(asked.cc)?;
    let bcc = checked_parties(asked.bcc)?;
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(Failure::new(
            code::INVALID_PARAMS,
            "An email needs someone to send it to.".to_string(),
        ));
    }
    let mut attachments = Vec::new();
    let mut total = 0u64;
    for attachment in asked.attachments {
        let bytes = STANDARD.decode(attachment.bytes.as_bytes()).map_err(|_| {
            Failure::new(
                code::INVALID_PARAMS,
                "An attachment could not be read.".to_string(),
            )
        })?;
        total = total.saturating_add(bytes.len() as u64);
        if total > MOST_ATTACHMENT_BYTES {
            return Err(Failure::new(
                code::INVALID_PARAMS,
                "The attachments are too large.".to_string(),
            ));
        }
        attachments.push(OutgoingAttachment {
            name: clean_text(&attachment.name),
            bytes,
        });
    }
    let (person, db) = mail_person(caller)?;
    let login = person.login().to_string();
    let (account, provider) = provider_of(shared, &db, &login).await?;
    let from_name = match db.mail_sent_name(&login).await.map_err(failed)? {
        Some(name) => Some(name),
        None => db
            .people()
            .await
            .map_err(failed)?
            .into_iter()
            .find(|person| person.login == login)
            .and_then(|person| person.name)
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty()),
    };
    let mut reply_source = None;
    let mut reply_thread = None;
    let mut forward_attachments = Vec::new();
    if let Some(message) = asked.reply_to {
        let source = db
            .mail_reply_source(&login, message)
            .await
            .map_err(failed)?
            .ok_or_else(|| {
                Failure::new(code::INVALID_PARAMS, "There is no such email.".to_string())
            })?;
        reply_thread = Some(source.provider_thread_id.clone());
        reply_source = Some(source);
    } else if let Some(message) = asked.forward {
        let sources = db
            .mail_forward_attachments(&login, message)
            .await
            .map_err(failed)?
            .ok_or_else(|| {
                Failure::new(code::INVALID_PARAMS, "There is no such email.".to_string())
            })?;
        for source in &sources {
            total = total.saturating_add(source.size);
        }
        if total > MOST_ATTACHMENT_BYTES {
            return Err(Failure::new(
                code::INVALID_PARAMS,
                "The attachments are too large.".to_string(),
            ));
        }
        for source in sources {
            let bytes = match provider.attachment(&Place(source.provider)).await {
                Ok(bytes) => bytes,
                Err(error) => {
                    return Err(provider_failure(shared, &login, &db, &account, error).await);
                }
            };
            total = total.saturating_add(bytes.len() as u64);
            if total > MOST_ATTACHMENT_BYTES {
                return Err(Failure::new(
                    code::INVALID_PARAMS,
                    "The attachments are too large.".to_string(),
                ));
            }
            forward_attachments.push(OutgoingAttachment {
                name: clean_text(&source.name),
                bytes,
            });
        }
    }
    attachments.extend(forward_attachments);
    let message_id = make_message_id(&account.address);
    let (in_reply_to, references) = match &reply_source {
        Some(source) => reply_headers(source),
        None => (None, None),
    };
    let reply_to = reply_source
        .as_ref()
        .map(|source| source.provider_id.clone());
    let subject = clean_text(&asked.subject);
    let text = clean_text(&asked.text);
    let outgoing = Outgoing {
        to: to.iter().map(provider_party).collect(),
        cc: cc.iter().map(provider_party).collect(),
        bcc: bcc.iter().map(provider_party).collect(),
        from_name: from_name.clone(),
        subject: subject.clone(),
        text: text.clone(),
        attachments,
        message_id: message_id.clone(),
        in_reply_to: in_reply_to.clone(),
        references: references.clone(),
        reply_to,
    };
    let sent = match provider.send(&outgoing).await {
        Ok(sent) => sent,
        Err(MailError::MaybeSent) => {
            return Err(Failure::new(
                code::MAYBE_SENT,
                "The email may have been sent, so it was not tried again.".to_string(),
            ));
        }
        Err(error) => {
            return Err(provider_failure(shared, &login, &db, &account, error).await);
        }
    };
    let time = crate::shared::unix_secs() as i64;
    let fingerprint = blank_mail::fingerprint(Some(&message_id), &account.address, &subject, time);
    let stored_attachments = outgoing
        .attachments
        .iter()
        .map(|attachment| NewAttachment {
            name: attachment.name.clone(),
            mime_type: "application/octet-stream".to_string(),
            size: attachment.bytes.len() as u64,
            provider: Value::Null,
        })
        .collect();
    let thread_provider = reply_thread.unwrap_or(sent.provider_thread_id);
    let mail = NewMail {
        provider_id: clean_text(&sent.provider_id),
        provider_thread_id: clean_text(&thread_provider),
        message_id: Some(message_id),
        in_reply_to,
        references,
        folder: DbMailFolder::Sent,
        from: DbMailParty {
            name: from_name,
            address: account.address.clone(),
        },
        to,
        cc,
        bcc,
        subject,
        text,
        time,
        read: true,
        fingerprint,
        attachments: stored_attachments,
    };
    let thread = db.store_sent_mail(&login, mail).await.map_err(|error| {
        tracing::warn!(
            reason = %format!("{error:#}"),
            "a sent email could not be kept"
        );
        Failure::new(
            code::FAILED,
            "The email was sent, but it could not be saved.".to_string(),
        )
    })?;
    shared.mail_readings.wake();
    tell_mail(shared, &login, &db, &account).await;
    Ok(MailSent { thread })
}

fn checked_parties(parties: Vec<ProtocolParty>) -> Result<Vec<DbMailParty>, Failure> {
    let mut out = Vec::with_capacity(parties.len());
    for party in parties {
        let address = party.address.trim().to_lowercase();
        if !plausible_address(&address) {
            return Err(Failure::new(
                code::INVALID_PARAMS,
                "That is not a plausible email address.".to_string(),
            ));
        }
        let name = party
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        out.push(DbMailParty { name, address });
    }
    Ok(out)
}

fn plausible_address(address: &str) -> bool {
    let mut parts = address.split('@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    !local.is_empty()
        && !domain.is_empty()
        && parts.next().is_none()
        && address.chars().count() <= 254
        && !address
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn provider_party(party: &DbMailParty) -> ProviderParty {
    ProviderParty {
        name: party.name.clone(),
        address: party.address.clone(),
    }
}

fn clean_text(text: &str) -> String {
    if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text.to_string()
    }
}

fn make_message_id(address: &str) -> String {
    let domain = address
        .rsplit_once('@')
        .map(|(_, domain)| domain.trim())
        .filter(|domain| !domain.is_empty())
        .unwrap_or("blank");
    let token: String = rand::rng()
        .sample_iter(Alphanumeric)
        .take(24)
        .map(char::from)
        .collect();
    format!("<{token}@{domain}>")
}

fn reply_headers(source: &blank_db::MailReplySource) -> (Option<String>, Option<String>) {
    let in_reply_to = source.message_id.clone();
    let references = match (&source.references, &source.message_id) {
        (Some(refs), Some(id)) => {
            if refs.split_whitespace().any(|part| part == id) {
                Some(refs.clone())
            } else {
                Some(format!("{refs} {id}"))
            }
        }
        (Some(refs), None) => Some(refs.clone()),
        (None, Some(id)) => Some(id.clone()),
        (None, None) => None,
    };
    (in_reply_to, references)
}

/// The person's mailbox account and a provider built from its kept secret.
async fn provider_of(
    shared: &Shared,
    db: &Database,
    login: &str,
) -> Result<(MailAccount, Box<dyn Provider>), Failure> {
    let account = db
        .mail_account(login)
        .await
        .map_err(failed)?
        .ok_or_else(not_connected)?;
    let secret = shared
        .folder()
        .and_then(|folder| mail_secrets::read(folder, login))
        .ok_or_else(not_connected)?;
    let provider = make_provider(shared.folder(), &account, &secret).ok_or_else(not_connected)?;
    Ok((account, provider))
}

/// The failure a provider call gave, in kinds the person's window can read.
async fn provider_failure(
    shared: &Shared,
    login: &str,
    db: &Database,
    account: &MailAccount,
    error: MailError,
) -> Failure {
    match error {
        MailError::Refused => {
            if shared.mail.set_refused(login) {
                tell_mail(shared, login, db, account).await;
            }
            Failure::new(code::FAILED, "The mailbox refused the sign-in.".to_string())
        }
        MailError::Unreachable => Failure::new(
            code::FAILED,
            "The mailbox could not be reached.".to_string(),
        ),
        MailError::PlaceTooOld => {
            Failure::new(code::FAILED, "The mailbox is out of date.".to_string())
        }
        MailError::MaybeSent => Failure::new(
            code::MAYBE_SENT,
            "The email may have been sent, so it was not tried again.".to_string(),
        ),
        MailError::Other(why) => {
            tracing::warn!(reason = %why, "a mailbox call failed");
            Failure::new(code::FAILED, "The mailbox could not do that.".to_string())
        }
    }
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
