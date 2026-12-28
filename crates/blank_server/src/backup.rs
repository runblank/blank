//! The one job that makes copies for the schedule, the copy command and an export.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use blank_db::{CopyError, CopyKind, CopyManifest, CopyStop, Database};
use blank_protocol::ExportReady;
use rand::{RngExt, distr::Alphanumeric};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, oneshot};

use crate::{
    export::Exports,
    shared::Shared,
    store::{CopyInfo, Stop, Store, UploadInfo},
};

/// The command that asks a running server for a copy, in the workspace's folder.
pub(crate) const COPY_SOCKET: &str = "blank-copy.sock";

/// What the machine knows of the newest copy in the store.
#[derive(Clone)]
pub(crate) enum NewestState {
    /// The service has not answered yet.
    Unknown,
    /// The service answered; `None` when the store holds no copy.
    Known(Option<CopyInfo>),
}

/// One kind of work that waits for the job.
pub(crate) enum Pending {
    Scheduled(oneshot::Sender<Result<CopyInfo, String>>),
    Copy(Vec<oneshot::Sender<Result<(), String>>>),
    Export(Vec<oneshot::Sender<Result<ExportReady, String>>>),
}

/// The work that waits for the job, in order. Of each kind only one waits.
#[derive(Default)]
pub(crate) struct Queue {
    pending: VecDeque<Pending>,
    running_scheduled: bool,
    running_export: Option<Vec<oneshot::Sender<Result<ExportReady, String>>>>,
}

impl Queue {
    fn push_copy(&mut self, waiter: oneshot::Sender<Result<(), String>>) {
        for pending in &mut self.pending {
            if let Pending::Copy(waiters) = pending {
                waiters.push(waiter);
                return;
            }
        }
        self.pending.push_back(Pending::Copy(vec![waiter]));
    }

    fn push_scheduled(&mut self, waiter: oneshot::Sender<Result<CopyInfo, String>>) {
        for pending in &mut self.pending {
            if let Pending::Scheduled(_) = pending {
                *pending = Pending::Scheduled(waiter);
                return;
            }
        }
        self.pending.push_back(Pending::Scheduled(waiter));
    }

    fn push_export(&mut self, waiter: oneshot::Sender<Result<ExportReady, String>>) {
        if let Some(waiters) = &mut self.running_export {
            waiters.push(waiter);
            return;
        }
        for pending in &mut self.pending {
            if let Pending::Export(waiters) = pending {
                waiters.push(waiter);
                return;
            }
        }
        self.pending.push_back(Pending::Export(vec![waiter]));
    }
}

/// The shared work of the machine's one copy job.
pub(crate) struct Backups {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) struct Inner {
    pub(crate) shared: Arc<Shared>,
    pub(crate) state_dir: PathBuf,
    pub(crate) copies_dir: PathBuf,
    pub(crate) store: Option<Store>,
    pub(crate) workspace: String,
    pub(crate) stop: Stop,
    pub(crate) queue: Mutex<Queue>,
    pub(crate) wake: Notify,
    pub(crate) schedule_wake: Notify,
    pub(crate) newest: Mutex<NewestState>,
    pub(crate) exports: Exports,
    pub(crate) copy_stop: Mutex<Option<CopyStop>>,
    making: AtomicBool,
    worker: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// Creates `path` with `mode` and removes everything inside it.
pub(crate) fn empty_dir(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(path)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let at = entry.path();
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(at)?;
        } else {
            fs::remove_file(at)?;
        }
    }
    Ok(())
}

/// Lets the copy command reach the running server through its socket.
#[cfg(unix)]
fn start_copy_socket(backups: &Arc<Backups>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let path = backups.inner.state_dir.join(COPY_SOCKET);
    let _ = fs::remove_file(&path);
    let listener = tokio::net::UnixListener::bind(&path)?;
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    let backups = backups.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = backups.inner.stop.wait() => break,
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        let backups = backups.clone();
                        tokio::spawn(async move { answer_copy_command(stream, backups).await });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                }
            }
        }
        let _ = fs::remove_file(backups.inner.state_dir.join(COPY_SOCKET));
    });
    Ok(())
}

/// Answers one request on the copy socket. Nothing but `copy` is accepted.
#[cfg(unix)]
async fn answer_copy_command(stream: tokio::net::UnixStream, backups: Arc<Backups>) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (reading, mut writing) = stream.into_split();
    let mut reader = BufReader::new(reading);
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(2), reader.read_line(&mut line)).await;
    if !matches!(read, Ok(Ok(_))) || line.trim() != "copy" {
        return;
    }
    let answer = match backups.request_copy().await {
        Ok(()) => serde_json::json!({ "ok": true }),
        Err(why) => serde_json::json!({ "ok": false, "error": why }),
    }
    .to_string();
    let _ = writing.write_all(answer.as_bytes()).await;
    let _ = writing.write_all(b"\n").await;
}

/// Asks the running server for a copy to the store right away, for another part of the
/// server to call after a business has moved in.
#[allow(dead_code)]
pub(crate) async fn copy_now(shared: &Arc<Shared>) -> Result<(), String> {
    let Some(backups) = shared.backups() else {
        return Err("there is no copy store on this machine".to_string());
    };
    backups.request_copy().await
}

/// A fresh name for a copy file or an export.
pub(crate) fn random_name(prefix: &str) -> String {
    let suffix: String = rand::rng()
        .sample_iter(&Alphanumeric)
        .take(16)
        .map(char::from)
        .collect();
    format!("{prefix}-{suffix}.blank")
}

/// How often the job checks whether it was told to stop while it waits for work.
pub(crate) const IDLE_WAIT: Duration = Duration::from_secs(1);

/// How much room is kept free on the disk when an export starts.
const FREE_ROOM: u64 = 2 * 1024 * 1024 * 1024;

/// The words an export fails with when the disk has no room for it.
pub(crate) const NO_ROOM: &str = "There is not enough room on the server for a copy.";

/// What went wrong in plain words, without naming a table, a file or a path.
pub(crate) fn plain_copy_error(error: &CopyError) -> &'static str {
    match error {
        CopyError::FileChanged => "a file changed while the copy was made",
        CopyError::Stopped => "the copy was stopped",
        CopyError::NewerFormat { .. } | CopyError::NewerBlank { .. } => {
            "this Blank could not read the copy"
        }
        CopyError::BadCopy(_) => "the copy was not whole",
        CopyError::UnsafeEntry(_) => "the copy held something unsafe",
        CopyError::TooLarge { .. } => "the copy was too large",
        CopyError::NotEmpty(_) => "the workspace folder was not empty",
        CopyError::Mismatch(_) => "the copy did not match what it should hold",
        CopyError::Failed(_) => "a part of the copy failed",
    }
}

/// Waits until the workspace is open and gives its database.
async fn open_database(inner: &Arc<Inner>) -> Result<Database, String> {
    loop {
        if inner.stop.is_stopped() {
            return Err("the server is stopping".to_string());
        }
        if let Some(db) = inner.shared.database() {
            return Ok(db);
        }
        if inner.shared.up_phase() == "failed" {
            return Err("the workspace could not be opened".to_string());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Makes a copy at `target`, trying again up to three times when a file changes while it
/// is made.
async fn make_copy_file(
    inner: &Arc<Inner>,
    target: &Path,
    kind: CopyKind,
) -> Result<(CopyManifest, u64), String> {
    let db = open_database(inner).await?;
    let mut changed = 0u32;
    loop {
        if inner.stop.is_stopped() {
            return Err("the server is stopping".to_string());
        }
        let copy_stop = CopyStop::new();
        *inner.copy_stop.lock().unwrap() = Some(copy_stop.clone());
        if inner.stop.is_stopped() {
            copy_stop.stop();
        }
        let path = target.to_path_buf();
        let copy_db = db.clone();
        let stop = copy_stop.clone();
        let made =
            tokio::task::spawn_blocking(move || copy_db.make_copy(&path, kind, &stop, |_| {}))
                .await;
        *inner.copy_stop.lock().unwrap() = None;
        match made {
            Ok(Ok(manifest)) => {
                let bytes = fs::metadata(target)
                    .map_err(|_| "the copy file could not be read".to_string())?
                    .len();
                return Ok((manifest, bytes));
            }
            Ok(Err(CopyError::FileChanged)) if changed < 3 => {
                changed += 1;
                let _ = fs::remove_file(target);
            }
            Ok(Err(error)) => return Err(plain_copy_error(&error).to_string()),
            Err(_) => return Err("the copy thread stopped".to_string()),
        }
    }
}

/// The size and SHA-256 of a copy file, read off the runtime's threads.
async fn upload_info(path: PathBuf, made_at: String) -> Result<UploadInfo, String> {
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let bytes = fs::metadata(&path)
            .map_err(|_| "the copy file could not be read".to_string())?
            .len();
        let mut file =
            fs::File::open(&path).map_err(|_| "the copy file could not be read".to_string())?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|_| "the copy file could not be read".to_string())?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        let sha256: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Ok(UploadInfo {
            bytes,
            sha256,
            made_at,
        })
    })
    .await
    .map_err(|_| "the copy file could not be read".to_string())?
}

/// How many bytes the files folder holds.
fn files_bytes(root: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            total = total.saturating_add(files_bytes(&entry.path()));
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// How many bytes are free on the disk at `path`.
fn free_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let stat = rustix::fs::statvfs(path).ok()?;
        Some(stat.f_bavail.saturating_mul(stat.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Fails when the disk has not twice the files folder's size plus two gigabytes free.
pub(crate) fn room_for_export(state_dir: &Path) -> Result<(), String> {
    let files = files_bytes(&state_dir.join("files"));
    let needed = files.saturating_mul(2).saturating_add(FREE_ROOM);
    match free_bytes(state_dir) {
        Some(free) if free < needed => Err(NO_ROOM.to_string()),
        _ => Ok(()),
    }
}

/// Marks that a copy is being made until it is dropped.
struct Making<'a>(&'a AtomicBool);

impl Drop for Making<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Backups {
    /// Makes the job's folder empty and keeps the work one machine can ask for.
    pub(crate) fn start(
        shared: Arc<Shared>,
        service: Option<crate::machine::Service>,
        state_dir: PathBuf,
        workspace: String,
    ) -> anyhow::Result<Arc<Backups>> {
        fs::create_dir_all(&state_dir)?;
        let copies_dir = state_dir.join("copies");
        empty_dir(&copies_dir)?;
        let store = service.map(|service| Store::new(service.address, service.secret_file));
        let inner = Arc::new(Inner {
            shared,
            state_dir,
            copies_dir,
            store,
            workspace,
            stop: Stop::new(),
            queue: Mutex::new(Queue::default()),
            wake: Notify::new(),
            schedule_wake: Notify::new(),
            newest: Mutex::new(NewestState::Unknown),
            exports: Exports::default(),
            copy_stop: Mutex::new(None),
            making: AtomicBool::new(false),
            worker: Mutex::new(None),
        });
        let backups = Arc::new(Backups { inner });
        let worker = backups.spawn_worker();
        *backups.inner.worker.lock().unwrap() = Some(worker);
        if backups.inner.store.is_some() {
            let scheduled = backups.clone();
            tokio::spawn(async move { crate::schedule::work(scheduled).await });
            #[cfg(unix)]
            start_copy_socket(&backups)?;
        }
        Ok(backups)
    }

    /// Stops the job and its schedule, waiting up to nine seconds for the job to end, and
    /// removes its socket and copy files.
    pub(crate) async fn shutdown(&self) {
        self.inner.stop.stop();
        if let Some(copy_stop) = self.inner.copy_stop.lock().unwrap().take() {
            copy_stop.stop();
        }
        self.wake_job_waiters();
        let handle = self.inner.worker.lock().unwrap().take();
        if let Some(mut handle) = handle
            && tokio::time::timeout(Duration::from_secs(9), &mut handle)
                .await
                .is_err()
        {
            handle.abort();
            let _ = handle.await;
        }
        self.inner.exports.clear();
        self.cleanup_copies();
        let _ = fs::remove_file(self.inner.state_dir.join(COPY_SOCKET));
    }

    /// When the newest copy in the store was made, when that is known.
    pub(crate) fn newest_state(&self) -> NewestState {
        self.inner.newest.lock().unwrap().clone()
    }

    /// Keeps what is known of the newest copy in the store.
    pub(crate) fn set_newest(&self, newest: NewestState) {
        *self.inner.newest.lock().unwrap() = newest;
    }

    /// When the newest copy in the store was made, when that is known.
    pub(crate) fn last_made_at(&self) -> Option<String> {
        match self.newest_state() {
            NewestState::Known(Some(copy)) => Some(copy.made_at),
            NewestState::Unknown | NewestState::Known(None) => None,
        }
    }

    /// Whether a copy is being made now.
    pub(crate) fn is_making(&self) -> bool {
        self.inner.making.load(Ordering::Acquire)
    }

    /// The exports the server keeps for the owner to download.
    pub(crate) fn exports(&self) -> &Exports {
        &self.inner.exports
    }

    /// Removes every copy file in the job's folder except the kept export.
    pub(crate) fn cleanup_copies(&self) {
        let keep = self.inner.exports.kept_path();
        if let Ok(entries) = fs::read_dir(&self.inner.copies_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if Some(&path) == keep.as_ref() {
                    continue;
                }
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    let _ = fs::remove_dir_all(path);
                } else {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }

    /// Queues a copy someone asked for and gives the answer when it is in the store.
    pub(crate) fn enqueue_copy(&self) -> oneshot::Receiver<Result<(), String>> {
        let (sender, receiver) = oneshot::channel();
        self.inner.queue.lock().unwrap().push_copy(sender);
        self.inner.wake.notify_one();
        receiver
    }

    /// Queues an export and gives the answer when the copy file is ready.
    pub(crate) fn enqueue_export(&self) -> oneshot::Receiver<Result<ExportReady, String>> {
        let (sender, receiver) = oneshot::channel();
        self.inner.queue.lock().unwrap().push_export(sender);
        self.inner.wake.notify_one();
        receiver
    }

    /// Queues a scheduled copy, unless one already waits or runs.
    pub(crate) fn enqueue_scheduled(&self) -> Option<oneshot::Receiver<Result<CopyInfo, String>>> {
        let mut queue = self.inner.queue.lock().unwrap();
        if queue.running_scheduled
            || queue
                .pending
                .iter()
                .any(|pending| matches!(pending, Pending::Scheduled(_)))
        {
            return None;
        }
        let (sender, receiver) = oneshot::channel();
        queue.push_scheduled(sender);
        drop(queue);
        self.inner.wake.notify_one();
        Some(receiver)
    }

    /// Asks for a copy now and waits until it is in the store.
    pub(crate) async fn request_copy(&self) -> Result<(), String> {
        let receiver = self.enqueue_copy();
        receiver
            .await
            .unwrap_or_else(|_| Err("the copy job stopped".to_string()))
    }

    /// Asks for an export now and waits until its file is ready.
    pub(crate) async fn request_export(&self) -> Result<ExportReady, String> {
        room_for_export(&self.inner.state_dir)?;
        let receiver = self.enqueue_export();
        receiver
            .await
            .unwrap_or_else(|_| Err("the copy job stopped".to_string()))
    }

    /// Wakes the schedule to ask whether a copy is due now.
    pub(crate) fn wake_schedule(&self) {
        self.inner.schedule_wake.notify_one();
    }

    /// Wakes the worker so it notices that the job was told to stop.
    pub(crate) fn wake_job_waiters(&self) {
        self.inner.wake.notify_one();
    }

    /// Makes a copy and sends it to the store, keeping what is known of the newest copy
    /// up to date.
    async fn make_and_upload(&self) -> Result<CopyInfo, String> {
        self.inner.making.store(true, Ordering::Release);
        let _making = Making(&self.inner.making);
        let started = Instant::now();
        let Some(store) = self.inner.store.as_ref() else {
            return Err("there is no copy store on this machine".to_string());
        };
        let target = self.inner.copies_dir.join(random_name("copy"));
        let result = async {
            let (manifest, _) = make_copy_file(&self.inner, &target, CopyKind::Full).await?;
            let info = upload_info(target.clone(), manifest.made_at).await?;
            store
                .upload(&self.inner.stop, &target, &info)
                .await
                .map_err(|error| error.to_string())
        }
        .await;
        match result {
            Ok(copy) => {
                self.set_newest(NewestState::Known(Some(copy.clone())));
                tracing::info!(
                    bytes = copy.bytes,
                    ms = started.elapsed().as_millis() as u64,
                    "a copy was sent to the store"
                );
                Ok(copy)
            }
            Err(why) => {
                let _ = fs::remove_file(&target);
                tracing::warn!(reason = %why, "a copy could not be sent to the store");
                Err(why)
            }
        }
    }

    /// Makes a copy and keeps it for the owner to download.
    async fn make_export(&self) -> Result<ExportReady, String> {
        self.inner.making.store(true, Ordering::Release);
        let _making = Making(&self.inner.making);
        let started = Instant::now();
        let target = self.inner.copies_dir.join(random_name("export"));
        let result = async {
            let (manifest, bytes) =
                make_copy_file(&self.inner, &target, CopyKind::OwnerDownload).await?;
            Ok::<_, String>(
                self.inner
                    .exports
                    .publish(target.clone(), bytes, manifest.made_at),
            )
        }
        .await;
        match result {
            Ok(ready) => {
                tracing::info!(
                    bytes = ready.bytes,
                    ms = started.elapsed().as_millis() as u64,
                    "a copy was made for export"
                );
                Ok(ready)
            }
            Err(why) => {
                let _ = fs::remove_file(&target);
                tracing::warn!(reason = %why, "a copy could not be made for export");
                Err(why)
            }
        }
    }

    /// Starts the one worker that makes copies, one job at a time.
    pub(crate) fn spawn_worker(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let backups = self.clone();
        tokio::spawn(async move { backups.work().await })
    }

    /// Works through the queue until told to stop, sharing jobs of the same kind.
    async fn work(self: Arc<Self>) {
        while !self.inner.stop.is_stopped() {
            let next = {
                let mut queue = self.inner.queue.lock().unwrap();
                match queue.pending.pop_front() {
                    None => None,
                    Some(Pending::Export(mut waiters)) => {
                        if let Some(current) = &mut queue.running_export {
                            current.append(&mut waiters);
                        } else {
                            queue.running_export = Some(waiters);
                        }
                        Some(Pending::Export(Vec::new()))
                    }
                    Some(Pending::Scheduled(waiter)) => {
                        queue.running_scheduled = true;
                        Some(Pending::Scheduled(waiter))
                    }
                    Some(Pending::Copy(waiters)) => Some(Pending::Copy(waiters)),
                }
            };
            let Some(next) = next else {
                tokio::select! {
                    _ = self.inner.wake.notified() => {}
                    _ = self.inner.stop.wait() => break,
                    () = tokio::time::sleep(IDLE_WAIT) => {}
                }
                continue;
            };
            match next {
                Pending::Scheduled(waiter) => {
                    let result = self.make_and_upload().await;
                    self.inner.queue.lock().unwrap().running_scheduled = false;
                    let _ = waiter.send(result);
                }
                Pending::Copy(waiters) => {
                    let result = self.make_and_upload().await;
                    for waiter in waiters {
                        let _ = waiter.send(match &result {
                            Ok(_) => Ok(()),
                            Err(why) => Err(why.clone()),
                        });
                    }
                }
                Pending::Export(_) => {
                    let result = self.make_export().await;
                    let waiters = self
                        .inner
                        .queue
                        .lock()
                        .unwrap()
                        .running_export
                        .take()
                        .unwrap_or_default();
                    for waiter in waiters {
                        let _ = waiter.send(result.clone());
                    }
                }
            }
            self.cleanup_copies();
        }
        self.fail_pending();
    }

    /// Answers everyone still waiting that the job is stopping.
    fn fail_pending(&self) {
        let (pending, export) = {
            let mut queue = self.inner.queue.lock().unwrap();
            queue.running_scheduled = false;
            (
                std::mem::take(&mut queue.pending),
                queue.running_export.take(),
            )
        };
        let stopping = || "the server is stopping".to_string();
        for pending in pending {
            match pending {
                Pending::Scheduled(waiter) => {
                    let _ = waiter.send(Err(stopping()));
                }
                Pending::Copy(waiters) => {
                    for waiter in waiters {
                        let _ = waiter.send(Err(stopping()));
                    }
                }
                Pending::Export(waiters) => {
                    for waiter in waiters {
                        let _ = waiter.send(Err(stopping()));
                    }
                }
            }
        }
        if let Some(waiters) = export {
            for waiter in waiters {
                let _ = waiter.send(Err(stopping()));
            }
        }
    }
}
