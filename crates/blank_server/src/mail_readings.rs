//! The one worker that reads threads for the AI, and the calls that ask about and queue
//! readings. Buttons go before the rest, then the oldest.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use blank_db::{
    Database, MailAddressThreads, MailKind as DbMailKind, MailThreadLine as DbThreadLine,
};
use blank_protocol::{
    Failure, MailAddressPermission as ProtocolAddressPermission, MailAiAddressOf, MailBeside,
    MailOfAddresses, MailOfAddressesOf, MailParty as ProtocolParty, MailReadByAiOf, MailStanding,
    MailThreadLine, Mailbox, Nothing, Notice, code,
};
use tokio::{sync::Notify, task::AbortHandle};

use crate::{
    mail_reader::{ReadingEnd, ReadingWork, read},
    shared::Shared,
};

/// How many threads one press of the button may ask for.
const MOST_BUTTON_THREADS: usize = 100;

/// How many addresses one read of threads may ask for.
const MOST_QUERY_ADDRESSES: usize = 50;

/// How often the worker looks again even with nothing to wake it.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// How long the worker waits after something went wrong.
const AFTER_ERROR: Duration = Duration::from_secs(2);

struct WorkerInner {
    wake: Option<Arc<Notify>>,
    task: Option<AbortHandle>,
}

/// The workspace's reading worker and the way to wake it.
pub(crate) struct Worker {
    inner: Mutex<WorkerInner>,
}

impl Worker {
    /// A worker that has not started.
    pub(crate) fn new() -> Worker {
        Worker {
            inner: Mutex::new(WorkerInner {
                wake: None,
                task: None,
            }),
        }
    }

    /// Wakes the worker to look for work now.
    pub(crate) fn wake(&self) {
        let wake = self.inner.lock().unwrap().wake.clone();
        if let Some(wake) = wake {
            wake.notify_one();
        }
    }

    /// Starts the worker, replacing an earlier one.
    pub(crate) fn start(&self, shared: Arc<Shared>) {
        let wake = Arc::new(Notify::new());
        let run_wake = wake.clone();
        let handle = tokio::spawn(async move { run(shared, run_wake).await });
        let abort = handle.abort_handle();
        let mut inner = self.inner.lock().unwrap();
        if let Some(old) = inner.task.replace(abort) {
            old.abort();
        }
        inner.wake = Some(wake);
    }

    /// Stops the worker. A reading under way is put back to waiting when the workspace
    /// opens again.
    pub(crate) fn stop(&self) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(task) = inner.task.take() {
            task.abort();
        }
        inner.wake = None;
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(task) = inner.task.take() {
                task.abort();
            }
            inner.wake = None;
        }
    }
}

/// Starts the reading worker once the workspace is open.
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
    shared.mail_readings.start(shared.clone());
}

async fn run(shared: Arc<Shared>, wake: Arc<Notify>) {
    let Some(db) = shared.database() else {
        return;
    };
    if let Err(error) = db.reset_mail_readings().await {
        tracing::warn!(
            reason = %format!("{error:#}"),
            "the readings that were under way could not be reset"
        );
    }
    loop {
        let Some(db) = shared.database() else {
            return;
        };
        match step(&shared, &db).await {
            Ok(true) => continue,
            Ok(false) => {
                let wait = db.mail_reading_wait_seconds().await.ok().flatten();
                if wait.is_some_and(|wait| wait <= 0) {
                    tokio::task::yield_now().await;
                    continue;
                }
                let wait = wait
                    .map(|wait| wait.clamp(1, LOOK_AGAIN.as_secs() as i64) as u64)
                    .map(Duration::from_secs)
                    .unwrap_or(LOOK_AGAIN);
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(wait) => {}
                }
            }
            Err(error) => {
                tracing::warn!(
                    reason = %format!("{error:#}"),
                    "a mail reading could not be handled"
                );
                let _ = db.reset_mail_readings().await;
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(AFTER_ERROR) => {}
                }
            }
        }
    }
}

async fn step(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<bool> {
    let Some(queued) = db.next_due_mail_reading().await? else {
        return Ok(false);
    };
    if queued.manual {
        let Some(fingerprints) = db
            .mail_thread_fingerprints(&queued.person, queued.thread_id)
            .await?
        else {
            db.drop_mail_reading(queued.id).await?;
            tell_people(shared, db, vec![queued.person.clone()]).await?;
            return Ok(true);
        };
        let tell_fingerprints = fingerprints.clone();
        let work = ReadingWork {
            id: queued.id,
            person: queued.person.clone(),
            thread_id: queued.thread_id,
            fingerprints,
            add: queued.add.clone(),
        };
        run_reading(shared, db, &queued, work, tell_fingerprints).await?;
        return Ok(true);
    }
    let mut holders = db.mail_reading_holders(&queued.fingerprint).await?;
    holders.sort_by(|a, b| {
        let a_anchor = a.person == queued.person;
        let b_anchor = b.person == queued.person;
        b_anchor
            .cmp(&a_anchor)
            .then_with(|| a.first_id.cmp(&b.first_id))
            .then_with(|| a.person.cmp(&b.person))
    });
    if holders.is_empty() {
        db.drop_mail_reading(queued.id).await?;
        tell_people(shared, db, vec![queued.person.clone()]).await?;
        return Ok(true);
    }
    let all_addresses: Vec<String> = holders
        .iter()
        .flat_map(|holder| holder.addresses.iter().cloned())
        .collect();
    let team: HashSet<String> = db
        .mail_team_addresses(all_addresses)
        .await?
        .into_iter()
        .collect();
    for holder in &holders {
        let mut seen = HashSet::new();
        let external: Vec<String> = holder
            .addresses
            .iter()
            .map(|address| address.trim().to_lowercase())
            .filter(|address| {
                !address.is_empty()
                    && *address != holder.account_address
                    && !team.contains(address)
                    && seen.insert(address.clone())
            })
            .collect();
        if external.is_empty() {
            continue;
        }
        let off: HashSet<String> = db
            .mail_ai_off_addresses(&holder.person)
            .await?
            .into_iter()
            .collect();
        let allowed: Vec<String> = external
            .into_iter()
            .filter(|address| !off.contains(address))
            .collect();
        if allowed.is_empty() {
            continue;
        }
        let person_db = if holder.person == db.person() {
            db.clone()
        } else {
            match db.open_person(&holder.person).await {
                Ok(person_db) => person_db,
                Err(_) => continue,
            }
        };
        let records = match person_db.mail_records_for_addresses(allowed).await {
            Ok(records) => records,
            Err(error) => {
                tracing::warn!(
                    reason = %format!("{error:#}"),
                    "a person's records could not be searched for a reading"
                );
                continue;
            }
        };
        if records.is_empty() {
            continue;
        }
        if let Some(fingerprints) = db
            .choose_mail_reading(queued.id, &holder.person, holder.thread_id)
            .await?
        {
            let mut tell_fingerprints = fingerprints.clone();
            if !tell_fingerprints
                .iter()
                .any(|known| known == &queued.fingerprint)
            {
                tell_fingerprints.push(queued.fingerprint.clone());
            }
            let work = ReadingWork {
                id: queued.id,
                person: holder.person.clone(),
                thread_id: holder.thread_id,
                fingerprints,
                add: None,
            };
            run_reading(shared, db, &queued, work, tell_fingerprints).await?;
            return Ok(true);
        }
        return Ok(true);
    }
    db.finish_mail_reading_none(queued.id).await?;
    let mut all: HashSet<String> = holders.into_iter().map(|holder| holder.person).collect();
    all.insert(queued.person.clone());
    all.extend(
        db.mail_reading_people(vec![queued.fingerprint.clone()])
            .await?,
    );
    tell_people(shared, db, all.into_iter().collect()).await?;
    Ok(true)
}

async fn run_reading(
    shared: &Arc<Shared>,
    db: &Database,
    queued: &blank_db::MailReadingQueued,
    work: ReadingWork,
    tell_fingerprints: Vec<String>,
) -> anyhow::Result<()> {
    let person = work.person.clone();
    let fingerprints = work.fingerprints.clone();
    let end = read(shared, work).await;
    match end {
        ReadingEnd::Suggested(_) | ReadingEnd::Nothing => {
            db.finish_mail_reading_read(queued.id, fingerprints).await?;
        }
        ReadingEnd::Later => {
            let next = queued.later_count + 1;
            db.later_mail_reading(queued.id, next, later_delay_seconds(next))
                .await?;
        }
        ReadingEnd::Failed => {
            let next = queued.fail_count + 1;
            db.fail_mail_reading(queued.id, next, next <= 2).await?;
        }
    }
    let mut people = db.mail_reading_people(tell_fingerprints).await?;
    people.push(person);
    people.push(queued.person.clone());
    tell_people(shared, db, people).await?;
    Ok(())
}

fn later_delay_seconds(count: i64) -> i64 {
    match count {
        1 => 60,
        2 => 300,
        3 => 900,
        n if n > 3 => {
            let steps = u32::try_from(n - 3).unwrap_or(u32::MAX).min(20);
            900i64.saturating_mul(1i64 << steps)
        }
        _ => 0,
    }
}

async fn tell_people(
    shared: &Arc<Shared>,
    db: &Database,
    people: Vec<String>,
) -> anyhow::Result<()> {
    let mut seen = HashSet::new();
    for login in people {
        if !seen.insert(login.clone()) {
            continue;
        }
        tell_mail_for(shared, db, &login).await;
    }
    Ok(())
}

async fn tell_mail_for(shared: &Shared, db: &Database, login: &str) {
    let live: Vec<_> = shared
        .live_people()
        .into_iter()
        .filter(|person| person.login() == login)
        .collect();
    if live.is_empty() {
        return;
    }
    let Ok(Some(account)) = db.mail_account(login).await else {
        return;
    };
    let standing = shared
        .mail
        .standing(login)
        .unwrap_or(MailStanding::Connected);
    let unread = db.mail_unread_count(login).await.unwrap_or(0);
    let kind = match account.kind {
        DbMailKind::Gmail => blank_protocol::MailKind::Gmail,
        DbMailKind::Outlook => blank_protocol::MailKind::Outlook,
    };
    let mailbox = Mailbox::Connected {
        kind,
        address: account.address,
        unread,
        standing,
    };
    for person in live {
        person.tell(Notice::Mail(Box::new(mailbox.clone())));
    }
}

/// What stands beside one of this person's threads for the AI.
pub(crate) async fn beside(
    db: &Database,
    person: &str,
    thread: i64,
) -> Result<MailBeside, Failure> {
    let beside = db
        .mail_beside(person, thread)
        .await
        .map_err(failed)?
        .ok_or_else(|| Failure::new(code::FAILED, "There is no such thread.".to_string()))?;
    Ok(MailBeside {
        reading: beside.reading,
        read: beside.read,
        stranger: beside.stranger.map(|party| ProtocolParty {
            name: party.name,
            address: party.address,
        }),
        suggestion: beside.suggestion,
    })
}

/// Queues readings of these threads straight away for the button.
pub(crate) async fn read_by_ai(
    shared: &Arc<Shared>,
    db: &Database,
    person: &str,
    asked: MailReadByAiOf,
) -> Result<Nothing, Failure> {
    if asked.threads.len() > MOST_BUTTON_THREADS {
        return Err(Failure::new(
            code::INVALID_PARAMS,
            format!("A button asks for at most {MOST_BUTTON_THREADS} threads."),
        ));
    }
    let changed = db
        .queue_mail_readings_by_ai(person, asked.threads, asked.add)
        .await
        .map_err(failed)?;
    if changed {
        shared.mail_readings.wake();
        tell_mail_for(shared, db, person).await;
    }
    Ok(Nothing {})
}

/// The thread lines of these addresses and whether each address may be read.
pub(crate) async fn of_addresses(
    db: &Database,
    person: &str,
    asked: MailOfAddressesOf,
) -> Result<MailOfAddresses, Failure> {
    if asked.addresses.len() > MOST_QUERY_ADDRESSES {
        return Err(Failure::new(
            code::INVALID_PARAMS,
            format!("At most {MOST_QUERY_ADDRESSES} addresses may be asked for."),
        ));
    }
    let found = db
        .mail_of_addresses(person, asked.addresses, asked.offset, asked.limit)
        .await
        .map_err(failed)?;
    Ok(mail_of_addresses(found))
}

fn mail_of_addresses(found: MailAddressThreads) -> MailOfAddresses {
    MailOfAddresses {
        threads: found.threads.into_iter().map(thread_line).collect(),
        total: found.total,
        addresses: found
            .addresses
            .into_iter()
            .map(|address| ProtocolAddressPermission {
                address: address.address,
                may_read: address.may_read,
            })
            .collect(),
    }
}

fn thread_line(line: DbThreadLine) -> MailThreadLine {
    MailThreadLine {
        id: line.id,
        people: line
            .people
            .into_iter()
            .map(|party| ProtocolParty {
                name: party.name,
                address: party.address,
            })
            .collect(),
        subject: line.subject,
        preview: line.preview,
        time: line.time,
        unread: line.unread,
        count: line.count,
        attachments: line.attachments,
    }
}

/// Turns one address on or off for the person's own mailbox.
pub(crate) async fn ai_address(
    shared: &Arc<Shared>,
    db: &Database,
    person: &str,
    asked: MailAiAddressOf,
) -> Result<Nothing, Failure> {
    let changed = db
        .set_mail_ai_address(person, &asked.address, asked.may_read)
        .await
        .map_err(failed)?;
    if changed {
        shared.mail_readings.wake();
        tell_mail_for(shared, db, person).await;
    }
    Ok(Nothing {})
}

fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}
