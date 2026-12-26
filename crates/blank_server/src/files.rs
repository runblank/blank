//! The files a request may read and change, and the editor programs that do it.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use blank_editors::tools::{ToolAnswer, ToolClient, ToolError};
use blank_editors::{FetchOutcome, FileKind};
use blank_protocol::ContextItem;
use rand::{RngExt, distr::Alphanumeric};
use serde_json::Value;

/// The folder inside a workspace that holds its files.
const FILES_FOLDER: &str = "files";

/// Why a request's file work did not finish.
pub(crate) enum FileError {
    /// The editor could not be downloaded.
    Download,
    /// There is no editor for this kind on this computer.
    NoEditor,
    /// The editor program did not start or stopped.
    Stopped,
    /// The editor program did not answer in time.
    TimedOut,
}

/// The folders one request may use, its editor programs and whether it was told to stop.
pub(crate) struct FileTurn {
    folders: Vec<PathBuf>,
    /// The folder of this request where new files and copies belong.
    fresh: Option<PathBuf>,
    stop: AtomicBool,
    starting: Mutex<()>,
    editors: Mutex<HashMap<FileKind, Arc<ToolClient>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl FileTurn {
    /// The files one request may use: the workspace's `files` folder and the folder of each
    /// file the person had open. A path that is not absolute or whose folder is not there is
    /// dropped and logged.
    pub(crate) fn new(workspace: Option<&Path>, context: &str, turn: i64) -> FileTurn {
        let mut folders = Vec::new();
        let mut fresh = None;
        if let Some(workspace) = workspace {
            let files = workspace.join(FILES_FOLDER);
            match fs::create_dir_all(&files) {
                Ok(()) => {
                    folders.push(files.clone());
                    fresh = new_folder(&files, turn);
                    if let Some(folder) = &fresh {
                        folders.push(folder.clone());
                    }
                }
                Err(error) => {
                    tracing::warn!(turn, %error, "could not make the workspace's files folder");
                }
            }
        }
        match serde_json::from_str::<Vec<ContextItem>>(context) {
            Ok(items) => {
                for item in items {
                    if crate::files_web::on_machine() {
                        continue;
                    }
                    let ContextItem::File { path } = item else {
                        continue;
                    };
                    match folder_of(&path) {
                        Some(folder) => {
                            if !folders.contains(&folder) {
                                folders.push(folder);
                            }
                        }
                        None => {
                            let reason = if Path::new(&path).is_absolute() {
                                "its folder is not there"
                            } else {
                                "the path is not absolute"
                            };
                            tracing::warn!(turn, path = %path, reason, "a file in view was dropped");
                        }
                    }
                }
            }
            Err(error) => {
                tracing::debug!(turn, %error, "the request's view could not be read for files");
            }
        }
        FileTurn {
            folders,
            fresh,
            stop: AtomicBool::new(false),
            starting: Mutex::new(()),
            editors: Mutex::new(HashMap::new()),
        }
    }

    /// The folders the editor programs of this request may use.
    pub(crate) fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// The folder of this request where new files and copies belong.
    pub(crate) fn fresh(&self) -> Option<&Path> {
        self.fresh.as_deref()
    }

    /// Lists the tools of the editor for `kind`, starting it when this request first needs it.
    pub(crate) fn list_tools(&self, kind: FileKind) -> Result<Vec<Value>, FileError> {
        let client = self.ensure_editor(kind)?;
        client.list().map_err(error_of)
    }

    /// Runs one tool of the editor for `kind`, starting it when this request first needs it.
    pub(crate) fn call_tool(
        &self,
        kind: FileKind,
        tool: &str,
        arguments: Value,
    ) -> Result<ToolAnswer, FileError> {
        let client = self.ensure_editor(kind)?;
        client.call(tool, arguments).map_err(error_of)
    }

    /// The editor for `kind`, started on its first use and kept for the rest of the request.
    fn ensure_editor(&self, kind: FileKind) -> Result<Arc<ToolClient>, FileError> {
        if self.stop.load(Ordering::SeqCst) {
            return Err(FileError::Stopped);
        }
        if let Some(client) = self.client(kind) {
            return Ok(client);
        }
        let _starting = lock(&self.starting);
        if self.stop.load(Ordering::SeqCst) {
            return Err(FileError::Stopped);
        }
        if let Some(client) = self.client(kind) {
            return Ok(client);
        }
        let program = match blank_editors::installed(kind) {
            Some(program) => program,
            None => match blank_editors::get(kind, &mut |_, _| {}, &self.stop) {
                FetchOutcome::Done(program) => program,
                FetchOutcome::NoEditor => return Err(FileError::NoEditor),
                FetchOutcome::Cancelled => return Err(FileError::Stopped),
                FetchOutcome::NoConnection
                | FetchOutcome::BrokenOff
                | FetchOutcome::WrongHash
                | FetchOutcome::WriteFailed => return Err(FileError::Download),
            },
        };
        if self.stop.load(Ordering::SeqCst) {
            return Err(FileError::Stopped);
        }
        let started = Arc::new(ToolClient::start(&program, &self.folders).map_err(error_of)?);
        let mut editors = lock(&self.editors);
        if self.stop.load(Ordering::SeqCst) {
            drop(editors);
            started.end();
            return Err(FileError::Stopped);
        }
        if let Some(existing) = editors.get(&kind) {
            let existing = existing.clone();
            drop(editors);
            started.end();
            return Ok(existing);
        }
        editors.insert(kind, started.clone());
        Ok(started)
    }

    /// The editor for `kind` when this request already started it.
    fn client(&self, kind: FileKind) -> Option<Arc<ToolClient>> {
        lock(&self.editors).get(&kind).cloned()
    }

    /// Ends the request's editors, whatever it was doing, and removes its folder when
    /// nothing was written in it.
    pub(crate) fn end(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let editors: Vec<Arc<ToolClient>> = {
            let mut running = lock(&self.editors);
            running.drain().map(|(_, client)| client).collect()
        };
        for client in editors {
            client.end();
        }
        if let Some(fresh) = &self.fresh
            && let Err(error) = fs::remove_dir(fresh)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!(%error, path = %fresh.display(), "a request's folder was left in place");
        }
    }
}

/// A new folder of twelve random letters and digits for one request's files.
fn new_folder(files: &Path, turn: i64) -> Option<PathBuf> {
    for _ in 0..8 {
        let name: String = rand::rng()
            .sample_iter(&Alphanumeric)
            .take(12)
            .map(char::from)
            .collect();
        let folder = files.join(name);
        match fs::create_dir(&folder) {
            Ok(()) => return Some(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                tracing::warn!(turn, %error, "could not make a folder for a request's new files");
                return None;
            }
        }
    }
    tracing::warn!(
        turn,
        "could not find a free folder for a request's new files"
    );
    None
}

fn error_of(error: ToolError) -> FileError {
    match error {
        ToolError::Stopped => FileError::Stopped,
        ToolError::TimedOut => FileError::TimedOut,
    }
}

/// The folder that holds the file at `path`, when `path` is absolute and its folder is there.
pub(crate) fn folder_of(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    let folder = path.parent()?;
    if !folder.is_dir() {
        return None;
    }
    Some(folder.to_path_buf())
}
