//! The one job that makes copies for the schedule, the copy command and an export.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use blank_db::CopyStop;
use blank_protocol::ExportReady;
use rand::{RngExt, distr::Alphanumeric};
use tokio::sync::{Notify, oneshot};

use crate::{
    export::Exports,
    shared::Shared,
    store::{CopyInfo, Stop, Store},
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
    pub(crate) newest: Mutex<NewestState>,
    pub(crate) exports: Exports,
    pub(crate) copy_stop: Mutex<Option<CopyStop>>,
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

impl Backups {
    /// Makes the job's folder empty and keeps the work one machine can ask for.
    pub(crate) fn start(
        shared: Arc<Shared>,
        service: Option<crate::machine::Service>,
        state_dir: PathBuf,
        workspace: String,
    ) -> anyhow::Result<Backups> {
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
            newest: Mutex::new(NewestState::Unknown),
            exports: Exports::default(),
            copy_stop: Mutex::new(None),
        });
        Ok(Backups { inner })
    }

    /// The store the machine sends copies to, when it has one.
    pub(crate) fn store(&self) -> Option<&Store> {
        self.inner.store.as_ref()
    }

    /// What is known of the newest copy in the store.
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
}
