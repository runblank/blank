//! The files a request may read and change, and the editor programs that do it.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use blank_core::SheetRef;
use blank_db::Database;
use blank_editors::tools::{ToolAnswer, ToolClient, ToolError};
use blank_editors::{FetchOutcome, FileKind};
use blank_protocol::ContextItem;
use rand::{RngExt, distr::Alphanumeric};
use serde_json::Value;

use crate::files_web::{self, Located};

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
    /// The workspace's folder, once the server has one.
    workspace: Option<PathBuf>,
    folders: Mutex<Vec<PathBuf>>,
    /// The folder of this request where new files and copies belong.
    fresh: Option<PathBuf>,
    /// The files of rows the person had open, on a machine.
    row_files: Vec<(SheetRef, String)>,
    /// The files of rows that were found, each with its row and the value that names it.
    found: Mutex<Vec<(PathBuf, SheetRef, String)>>,
    /// The files its editors were told about, which they may hold open until it is over.
    used: Mutex<Vec<PathBuf>>,
    /// The files the person may look at and not change, each with the copy that stands for it
    /// here until the request is over.
    copies: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// Held while a file is copied, so that each is copied once.
    copying: tokio::sync::Mutex<()>,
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
        let machine = crate::files_web::on_machine();
        let mut folders = Vec::new();
        let mut fresh = None;
        let mut row_files = Vec::new();
        if let Some(workspace) = workspace {
            let files = workspace.join(FILES_FOLDER);
            match fs::create_dir_all(&files) {
                Ok(()) => {
                    if !machine {
                        folders.push(files.clone());
                    }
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
                    match item {
                        ContextItem::File { path } if !machine => match folder_of(&path) {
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
                        },
                        ContextItem::RowFile { at, value } if machine => {
                            row_files.push((at, value));
                        }
                        _ => {}
                    }
                }
            }
            Err(error) => {
                tracing::debug!(turn, %error, "the request's view could not be read for files");
            }
        }
        FileTurn {
            workspace: workspace.map(Path::to_path_buf),
            folders: Mutex::new(folders),
            fresh,
            row_files,
            ..FileTurn::in_folder(None)
        }
    }

    /// Work in one folder, outside of any request.
    pub(crate) fn in_folder(folder: Option<PathBuf>) -> FileTurn {
        FileTurn {
            workspace: None,
            folders: Mutex::new(folder.into_iter().collect()),
            fresh: None,
            row_files: Vec::new(),
            found: Mutex::new(Vec::new()),
            used: Mutex::new(Vec::new()),
            copies: Mutex::new(Vec::new()),
            copying: tokio::sync::Mutex::new(()),
            stop: AtomicBool::new(false),
            starting: Mutex::new(()),
            editors: Mutex::new(HashMap::new()),
        }
    }

    /// Whether this request may use the file at `path`, whose links were followed.
    pub(crate) fn may_use(&self, path: &Path) -> bool {
        lock(&self.folders)
            .iter()
            .any(|folder| fs::canonicalize(folder).is_ok_and(|folder| path.starts_with(folder)))
    }

    /// The row that brought the file at `path` into this request, with the value that names it.
    pub(crate) fn row_of(&self, path: &Path) -> Option<(SheetRef, String)> {
        let found = lock(&self.found);
        let row = found.iter().find(|(at, _, _)| at == path);
        row.map(|(_, at, value)| (at.clone(), value.clone()))
    }

    /// Whether an editor of this request may have the file at `path` open.
    pub(crate) fn uses(&self, path: &Path) -> bool {
        fs::canonicalize(path).is_ok_and(|path| lock(&self.used).contains(&path))
    }

    /// Remembers every file these arguments of a tool name.
    fn note_used(&self, value: &Value) {
        match value {
            Value::String(text) if Path::new(text).is_absolute() => {
                if let Ok(path) = fs::canonicalize(text)
                    && !lock(&self.used).contains(&path)
                {
                    lock(&self.used).push(path);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| self.note_used(item)),
            Value::Object(fields) => fields.values().for_each(|item| self.note_used(item)),
            _ => {}
        }
    }

    /// Remembers a file of a row and lets this request use its folder.
    fn add_row_file(&self, path: &Path, at: &SheetRef, value: &str) {
        if let Some(folder) = path.parent() {
            self.add_root(folder.to_path_buf());
        }
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if self.row_of(&path).is_none() {
            lock(&self.found).push((path, at.clone(), value.to_string()));
        }
    }

    /// Adds what this person may reach on a machine: every file for the owner, and the
    /// folders of the row files they had open for everybody else.
    pub(crate) async fn prepare(&self, db: &Database, admin: bool) {
        if !crate::files_web::on_machine() {
            return;
        }
        let Some(workspace) = self.workspace.as_deref() else {
            return;
        };
        if admin {
            self.add_root(workspace.join(FILES_FOLDER));
            return;
        }
        for (at, value) in &self.row_files {
            if let Some(found) = crate::files_web::locate(db, workspace, at, value, admin).await {
                self.take_row_file(db, admin, &found, at, value).await;
            }
        }
    }

    /// Looks up each row the AI named as this person, adds the folder of each file found
    /// and gives their full paths. `None` when any is not there for this person.
    pub(crate) async fn row_paths(
        &self,
        db: &Database,
        admin: bool,
        rows: &[(String, String, String)],
    ) -> Option<Vec<PathBuf>> {
        let workspace = self.workspace.as_deref()?;
        let mut found = Vec::with_capacity(rows.len());
        for (sheet, key, value) in rows {
            let at = SheetRef {
                kind: sheet.clone(),
                key: key.clone(),
            };
            let located = crate::files_web::locate(db, workspace, &at, value, admin).await?;
            found.push((located, at, value));
        }
        let mut paths = Vec::with_capacity(found.len());
        for (found, at, value) in &found {
            paths.push(self.take_row_file(db, admin, found, at, value).await?);
        }
        Some(paths)
    }

    /// Lets this request use the file of a row and gives its path. Somebody who may look at it
    /// and not change it gets a copy, and nothing of the file itself.
    async fn take_row_file(
        &self,
        db: &Database,
        admin: bool,
        found: &Located,
        at: &SheetRef,
        value: &str,
    ) -> Option<PathBuf> {
        if admin || !files_web::on_machine() || self.may_change(db, found).await {
            self.add_row_file(&found.path, at, value);
            return Some(found.path.clone());
        }
        self.copy_to_read(&found.path).await
    }

    async fn may_change(&self, db: &Database, found: &Located) -> bool {
        let may = files_web::may_change(db, found).await;
        may.unwrap_or_else(|error| {
            tracing::error!(reason = %format!("{error:#}"), "could not ask whether a file may be changed");
            false
        })
    }

    /// The copy of the file at `path` for this request, in a folder of its own. It is made when
    /// the request first needs it.
    async fn copy_to_read(&self, path: &Path) -> Option<PathBuf> {
        let _one = self.copying.lock().await;
        if let Some(copy) = self.copy_of(path) {
            return Some(copy);
        }
        let (fresh, of) = (self.fresh.clone()?, path.to_path_buf());
        let copied = tokio::task::spawn_blocking(move || {
            let folder = new_folder(&fresh, 0)?;
            let copy = folder.join(of.file_name()?);
            if let Err(error) = fs::copy(&of, &copy) {
                tracing::warn!(%error, "could not copy a file to read");
                let _ = fs::remove_dir_all(&folder);
                return None;
            }
            Some(copy)
        });
        let copy = copied.await.ok().flatten()?;
        let mut copies = lock(&self.copies);
        if self.stop.load(Ordering::SeqCst) {
            remove_copy(&copy);
            return None;
        }
        copies.push((path.to_path_buf(), copy.clone()));
        Some(copy)
    }

    fn copy_of(&self, path: &Path) -> Option<PathBuf> {
        let copies = lock(&self.copies);
        let made = copies.iter().find(|(of, _)| of == path);
        made.map(|(_, copy)| copy.clone())
    }

    /// Whether the file at `path`, whose links were followed, is a copy to read.
    pub(crate) fn is_copy(&self, path: &Path) -> bool {
        let copies = lock(&self.copies);
        let same = |copy: &Path| fs::canonicalize(copy).is_ok_and(|copy| copy == path);
        copies.iter().any(|(_, copy)| same(copy))
    }

    /// The copies to read, each with what the AI is told of it.
    pub(crate) fn copies(&self) -> Vec<(PathBuf, String)> {
        let copies = lock(&self.copies);
        let told = copies.iter().map(|(of, copy)| {
            let only = only_to_read(own_file_name(&of.to_string_lossy()));
            (
                copy.clone(),
                format!("{only} {} is a copy to read.", copy.display()),
            )
        });
        told.collect()
    }

    /// The folders the editor programs of this request may use.
    pub(crate) fn folders(&self) -> Vec<PathBuf> {
        lock(&self.folders).clone()
    }

    /// Adds a folder this request may use, ending running editors so the next call starts
    /// them anew with it. A folder inside one already given changes nothing.
    pub(crate) fn add_root(&self, folder: PathBuf) {
        let editors: Vec<Arc<ToolClient>> = {
            let _starting = lock(&self.starting);
            let mut folders = lock(&self.folders);
            if folders.iter().any(|root| folder.starts_with(root)) {
                return;
            }
            folders.push(folder);
            lock(&self.editors)
                .drain()
                .map(|(_, client)| client)
                .collect()
        };
        for client in editors {
            client.end();
        }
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
        self.note_used(&arguments);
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
        let roots = lock(&self.folders).clone();
        let started = Arc::new(ToolClient::start(&program, &roots).map_err(error_of)?);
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
        self.end_editors();
        for (_, copy) in lock(&self.copies).drain(..) {
            remove_copy(&copy);
        }
        if let Some(fresh) = &self.fresh
            && let Err(error) = fs::remove_dir(fresh)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!(%error, path = %fresh.display(), "a request's folder was left in place");
        }
    }

    /// Ends every editor this request started and lets go of them.
    fn end_editors(&self) {
        let editors: Vec<Arc<ToolClient>> = {
            let mut running = lock(&self.editors);
            running.drain().map(|(_, client)| client).collect()
        };
        for client in editors {
            client.end();
        }
    }
}

/// What the AI is told of a file that its person may look at and not change.
pub(crate) fn only_to_read(name: &str) -> String {
    format!("This person may look at {name} but not change it.")
}

/// Removes a copy to read with its folder.
fn remove_copy(copy: &Path) {
    if let Some(folder) = copy.parent()
        && let Err(error) = fs::remove_dir_all(folder)
    {
        tracing::warn!(%error, "a copy to read was left in place");
    }
}

/// A new folder of twelve random letters and digits for one request's files, or for one
/// action's.
pub(crate) fn new_folder(files: &Path, turn: i64) -> Option<PathBuf> {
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

/// The file's name alone from a path on this computer or a Windows one.
pub(crate) fn own_file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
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
