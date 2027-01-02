//! The files of a business on a machine, answered over its public port.
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use axum::{
    Extension, Router,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use blank_core::FieldKind;
use blank_core::Sheet;
use blank_core::SheetRef;
use blank_core::file_field::{self, FILES_FOLDER};
use blank_db::Database;
use blank_protocol::{Notice, PROTOCOL_VERSION};
use futures_util::StreamExt;
use rand::{RngExt, distr::Alphanumeric};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{door::Visitor, pass::Role, shared::Shared};
/// The path of the files' address.
pub(crate) const PATH: &str = "/files";
/// The folder outside the files folder where a save is written before it is put in place.
const TEMP_FOLDER: &str = ".blank-files-tmp";
/// The room that must be left on the disk after a file is written.
const LEAST_FREE: u64 = 1024 * 1024 * 1024;
/// How long a body may stand still before its save is given up.
const STILL: Duration = Duration::from_secs(60);
/// How many files are being sent or saved over the web now.
static ACTIVE_FILES: AtomicUsize = AtomicUsize::new(0);

/// Counts one file being sent or saved until it is dropped.
pub(crate) struct FileBusy;

impl Drop for FileBusy {
    fn drop(&mut self) {
        ACTIVE_FILES.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Counts one file being sent or saved now.
pub(crate) fn hold_file() -> FileBusy {
    ACTIVE_FILES.fetch_add(1, Ordering::AcqRel);
    FileBusy
}

/// Whether a file is being sent or saved now.
pub(crate) fn files_busy() -> bool {
    ACTIVE_FILES.load(Ordering::Acquire) > 0
}

/// The writers' lock for each file.
static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
/// The machine's workspace folder, once the server has started.
static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
/// The machine's workspace folder, when this server runs as a machine.
pub(crate) fn workspace_folder() -> Option<&'static Path> {
    FOLDER.get().and_then(|folder| folder.as_deref())
}
/// Whether this server runs as a machine.
pub(crate) fn on_machine() -> bool {
    FOLDER.get().is_some()
}
/// The writers' lock for the file at `path`.
pub(crate) fn file_lock(path: &Path) -> Arc<tokio::sync::Mutex<()>> {
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = locks
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    map.entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}
#[derive(Deserialize)]
struct Asked {
    protocol: Option<u32>,
    sheet: Option<String>,
    key: Option<String>,
    value: Option<String>,
    name: Option<String>,
}
/// The routes for the files of a business on a machine.
pub(crate) fn routes(folder: Option<PathBuf>) -> Router<Arc<Shared>> {
    if let Some(folder) = &folder {
        clean_leftovers(folder);
    }
    let _ = FOLDER.set(folder.clone());
    Router::new()
        .route(
            PATH,
            get(get_file).head(head_file).put(put_file).post(post_file),
        )
        .layer(Extension(folder))
}
fn clean_leftovers(workspace: &Path) {
    let temp = workspace.join(TEMP_FOLDER);
    if temp.exists()
        && let Err(error) = fs::remove_dir_all(&temp)
    {
        tracing::warn!(reason = %format!("{error}"), "a temp file from an earlier run could not be removed");
    }
}
/// Marks each file field of a machine's sheet whose stored value names no file there.
pub(crate) fn mark_missing_on_machine(sheet: &mut Sheet) {
    let Some(workspace) = workspace_folder() else {
        return;
    };
    let mut looked_up: HashMap<String, bool> = HashMap::new();
    for field in &mut sheet.fields {
        let is_file = field
            .edit
            .as_ref()
            .is_some_and(|edit| edit.kind == FieldKind::File);
        if !is_file || file_field::file_parts(&field.value).is_none() {
            continue;
        }
        let exists = *looked_up
            .entry(field.value.clone())
            .or_insert_with(|| regular_file(workspace, &field.value).is_some());
        field.missing = !exists;
    }
}
fn error(status: StatusCode, code: &str) -> Response {
    let body = json!({ "error": code }).to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}
fn json_ok(body: Value) -> Response {
    let text = body.to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        text,
    )
        .into_response()
}
fn refused(status: StatusCode) -> Response {
    let code = match status {
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        _ => "refused",
    };
    error(status, code)
}
async fn open(
    shared: &Arc<Shared>,
    headers: &HeaderMap,
    folder: Option<PathBuf>,
    protocol: Option<u32>,
) -> Result<(Visitor, Database, PathBuf), Response> {
    let visitor = crate::door::let_in(shared, headers)
        .await
        .map_err(refused)?;
    if protocol != Some(PROTOCOL_VERSION) {
        return Err(error(StatusCode::UPGRADE_REQUIRED, "wrong_protocol"));
    }
    let Some(db) = visitor.db.clone() else {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "opening"));
    };
    let Some(folder) = folder else {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "opening"));
    };
    Ok((visitor, db, folder))
}
/// The path of the regular file that `value` names inside `workspace`, or `None` when the
/// value leaves the files folder or names a link or something that is not a regular file.
fn regular_file(workspace: &Path, value: &str) -> Option<PathBuf> {
    let parts = file_field::file_parts(value)?;
    let mut path = workspace.join(FILES_FOLDER);
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        let meta = fs::symlink_metadata(&path).ok()?;
        let last = index + 1 == parts.len();
        if meta.file_type().is_symlink() {
            return None;
        }
        if last && !meta.is_file() {
            return None;
        }
        if !last && !meta.is_dir() {
            return None;
        }
    }
    Some(path)
}
/// A file that belongs to a row this person may see, and where its field sits.
pub(crate) struct Located {
    pub(crate) path: PathBuf,
    table: String,
    key: Value,
    column: String,
}
/// A path from a file field of `at` that this person may see, or `None`.
pub(crate) async fn locate(
    db: &Database,
    workspace: &Path,
    at: &SheetRef,
    value: &str,
    admin: bool,
) -> Option<Located> {
    let sheet = db
        .sheet(at.kind.clone(), at.key.clone())
        .await
        .ok()
        .flatten()?;
    let field = sheet.fields.iter().find(|field| {
        field.value == value
            && field
                .edit
                .as_ref()
                .is_some_and(|edit| edit.kind == FieldKind::File)
    })?;
    let edit = field.edit.as_ref()?;
    let row = sheet.row.as_ref()?;
    if !admin && !file_field::has_private_folder(value) {
        return None;
    }
    Some(Located {
        path: regular_file(workspace, value)?,
        table: row.table.clone(),
        key: row.key.clone(),
        column: edit.column.clone(),
    })
}
/// Whether this person may save the file that was found.
pub(crate) async fn may_change(db: &Database, found: &Located) -> anyhow::Result<bool> {
    db.can_change_column(&found.table, found.key.clone(), &found.column)
        .await
}
/// The folder that holds a file, opened as a handle on Unix so a link swapped in later
/// cannot send a save somewhere else.
#[cfg(unix)]
type Parent = rustix::fd::OwnedFd;
#[cfg(not(unix))]
type Parent = PathBuf;
/// Opens the folder that holds `value` inside `workspace` without following a link, and
/// gives it with the file's own name.
#[cfg(unix)]
fn open_parent(workspace: &Path, value: &str) -> Option<(Parent, String)> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    let parts = file_field::file_parts(value)?;
    let (name, folders) = parts.split_last()?;
    let dir = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut at = openat(CWD, workspace.join(FILES_FOLDER), dir, Mode::empty()).ok()?;
    for folder in folders {
        at = openat(&at, *folder, dir, Mode::empty()).ok()?;
    }
    Some((at, (*name).to_string()))
}
/// Opens the folder that holds `value` on systems without handle-relative opens.
#[cfg(not(unix))]
fn open_parent(workspace: &Path, value: &str) -> Option<(Parent, String)> {
    let parts = file_field::file_parts(value)?;
    let (name, folders) = parts.split_last()?;
    let mut folder = workspace.join(FILES_FOLDER);
    for part in folders {
        folder.push(part);
        if fs::symlink_metadata(&folder).ok()?.file_type().is_symlink() {
            return None;
        }
    }
    Some((folder, (*name).to_string()))
}
/// Moves the file at `temp` into `parent` under `name`.
#[cfg(unix)]
fn rename_into(parent: &Parent, name: &str, temp: &Path) -> io::Result<()> {
    rustix::fs::renameat(rustix::fs::CWD, temp, parent, name).map_err(io::Error::from)
}
/// Moves the file at `temp` into `parent` under `name`.
#[cfg(not(unix))]
fn rename_into(parent: &Parent, name: &str, temp: &Path) -> io::Result<()> {
    fs::rename(temp, parent.join(name))
}
/// The open regular file that `value` names inside `workspace`, with its metadata. Opens
/// each part without following a link, so the file read is the one that was checked.
#[cfg(unix)]
fn open_regular(workspace: &Path, value: &str) -> Option<(fs::File, fs::Metadata)> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    let parts = file_field::file_parts(value)?;
    let dir = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let file = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let mut at = openat(CWD, workspace.join(FILES_FOLDER), dir, Mode::empty()).ok()?;
    for (index, part) in parts.iter().enumerate() {
        let last = index + 1 == parts.len();
        let opened = openat(&at, *part, if last { file } else { dir }, Mode::empty()).ok()?;
        if last {
            let file = fs::File::from(opened);
            let meta = file.metadata().ok()?;
            return meta.is_file().then_some((file, meta));
        }
        at = opened;
    }
    None
}
#[cfg(not(unix))]
fn open_regular(workspace: &Path, value: &str) -> Option<(fs::File, fs::Metadata)> {
    let path = regular_file(workspace, value)?;
    let file = fs::File::open(&path).ok()?;
    let meta = file.metadata().ok()?;
    meta.is_file().then_some((file, meta))
}
/// The file's version, made from its change time and its size.
fn version_of(meta: &fs::Metadata) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        format!(
            "{:x}.{:x}-{:x}",
            meta.ctime(),
            meta.ctime_nsec(),
            meta.len()
        )
    }
    #[cfg(not(unix))]
    {
        let changed = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_nanos())
            .unwrap_or_default();
        format!("{changed:x}-{:x}", meta.len())
    }
}
/// Whether `headers` says a cached copy of `etag` is still good.
fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|shown| {
            shown.split(',').any(|part| {
                let part = part.trim();
                part == "*" || part == etag || part.strip_prefix("W/") == Some(etag)
            })
        })
}
/// Whether `headers` says the file is still at `etag`.
fn if_match_holds(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|shown| {
            shown.split(',').any(|part| {
                let part = part.trim();
                part == "*" || part == etag || part.strip_prefix("W/") == Some(etag)
            })
        })
}
async fn head_file(
    State(shared): State<Arc<Shared>>,
    Extension(folder): Extension<Option<PathBuf>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    read_file(shared, folder, asked, headers, true).await
}
async fn get_file(
    State(shared): State<Arc<Shared>>,
    Extension(folder): Extension<Option<PathBuf>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    read_file(shared, folder, asked, headers, false).await
}
async fn read_file(
    shared: Arc<Shared>,
    folder: Option<PathBuf>,
    asked: Asked,
    headers: HeaderMap,
    head: bool,
) -> Response {
    let (visitor, db, workspace) = match open(&shared, &headers, folder, asked.protocol).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let (Some(sheet), Some(key), Some(value)) = (asked.sheet, asked.key, asked.value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let at = SheetRef { kind: sheet, key };
    let admin = visitor.claims.role == Role::Admin;
    let Some(found) = locate(&db, &workspace, &at, &value, admin).await else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let Some((file, meta)) = open_regular(&workspace, &value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let allow = match db
        .can_change_column(&found.table, found.key.clone(), &found.column)
        .await
    {
        Ok(true) => "GET, HEAD, PUT",
        Ok(false) => "GET, HEAD",
        Err(failure) => {
            tracing::error!(reason = %format!("{failure:#}"), "could not ask whether a file may be changed");
            "GET, HEAD"
        }
    };
    let etag = format!("\"{}\"", version_of(&meta));
    if if_none_match(&headers, &etag) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, etag)
            .header(header::ALLOW, allow)
            .body(Body::empty())
            .unwrap_or_else(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "failed"));
    }
    let built = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, meta.len().to_string())
        .header(header::ETAG, etag)
        .header(header::ALLOW, allow)
        .body(Body::empty());
    let mut response = match built {
        Ok(response) => response,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
    };
    if head {
        return response;
    }
    let file = tokio::fs::File::from_std(file);
    let remaining = meta.len();
    let stream = futures_util::stream::unfold(
        (file, hold_file(), remaining),
        |(mut file, busy, remaining)| async move {
            if remaining == 0 {
                return None;
            }
            let mut buf = vec![0u8; remaining.min(64 * 1024) as usize];
            match file.read(&mut buf).await {
                Ok(0) => None,
                Ok(n) => {
                    buf.truncate(n);
                    Some((
                        Ok::<Vec<u8>, std::io::Error>(buf),
                        (file, busy, remaining - n as u64),
                    ))
                }
                Err(error) => Some((Err(error), (file, busy, 0))),
            }
        },
    );
    *response.body_mut() = Body::from_stream(stream);
    response
}
struct TempFile {
    path: PathBuf,
    file: tokio::fs::File,
    kept: bool,
}
impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.kept {
            let _ = fs::remove_file(&self.path);
        }
    }
}
async fn new_temp(workspace: &Path) -> io::Result<TempFile> {
    let folder = workspace.join(TEMP_FOLDER);
    tokio::fs::create_dir_all(&folder).await?;
    for _ in 0..8 {
        let name: String = rand::rng()
            .sample_iter(&Alphanumeric)
            .take(24)
            .map(char::from)
            .collect();
        let path = folder.join(name);
        let opened = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await;
        match opened {
            Ok(file) => {
                return Ok(TempFile {
                    path,
                    file,
                    kept: false,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no temporary file",
    ))
}
fn content_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}
fn has_room(workspace: &Path, bytes: u64) -> bool {
    #[cfg(unix)]
    {
        match rustix::fs::statvfs(workspace) {
            Ok(stats) => {
                let free = stats.f_bavail.saturating_mul(stats.f_frsize);
                free >= LEAST_FREE.saturating_add(bytes)
            }
            Err(_) => true,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (workspace, bytes);
        true
    }
}
async fn write_body(
    body: Body,
    expected: u64,
    file: &mut tokio::fs::File,
    workspace: &Path,
) -> Result<(), StatusCode> {
    let mut stream = body.into_data_stream();
    let mut total = 0u64;
    loop {
        let next = tokio::time::timeout(STILL, stream.next())
            .await
            .map_err(|_| StatusCode::REQUEST_TIMEOUT)?;
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|_| StatusCode::BAD_REQUEST)?;
        total = total
            .checked_add(chunk.len() as u64)
            .ok_or(StatusCode::BAD_REQUEST)?;
        if total > expected {
            return Err(StatusCode::BAD_REQUEST);
        }
        if !has_room(workspace, 0) {
            return Err(StatusCode::INSUFFICIENT_STORAGE);
        }
        if let Err(error) = file.write_all(&chunk).await {
            if error.raw_os_error() == Some(28) {
                return Err(StatusCode::INSUFFICIENT_STORAGE);
            }
            return Err(StatusCode::INTERNAL_SERVER_ERROR);
        }
    }
    if total != expected {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
}
async fn put_file(
    State(shared): State<Arc<Shared>>,
    Extension(folder): Extension<Option<PathBuf>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let (visitor, db, workspace) = match open(&shared, &headers, folder, asked.protocol).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let Some(len) = content_length(&headers) else {
        return error(StatusCode::LENGTH_REQUIRED, "length_required");
    };
    let (Some(sheet), Some(key), Some(value)) = (asked.sheet, asked.key, asked.value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let at = SheetRef { kind: sheet, key };
    let admin = visitor.claims.role == Role::Admin;
    let Some(found) = locate(&db, &workspace, &at, &value, admin).await else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let allowed = match db
        .can_change_column(&found.table, found.key.clone(), &found.column)
        .await
    {
        Ok(allowed) => allowed,
        Err(failure) => {
            tracing::error!(reason = %format!("{failure:#}"), "could not ask whether a file field may be changed");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
        }
    };
    if !allowed {
        return error(StatusCode::FORBIDDEN, "read_only");
    }
    let Some((_, old_meta)) = open_regular(&workspace, &value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let old_version = version_of(&old_meta);
    let old_permissions = old_meta.permissions();
    if !if_match_holds(&headers, &format!("\"{old_version}\"")) {
        return error(StatusCode::PRECONDITION_FAILED, "changed");
    }
    if !has_room(&workspace, len) {
        return error(StatusCode::INSUFFICIENT_STORAGE, "full");
    }
    let mut temp = match new_temp(&workspace).await {
        Ok(temp) => temp,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
    };
    let _busy = hold_file();
    if let Err(status) = write_body(body, len, &mut temp.file, &workspace).await {
        let code = match status {
            StatusCode::BAD_REQUEST => "bad_body",
            StatusCode::REQUEST_TIMEOUT => "slow_body",
            StatusCode::INSUFFICIENT_STORAGE => "full",
            _ => "failed",
        };
        return error(status, code);
    }
    if temp.file.flush().await.is_err()
        || temp.file.sync_all().await.is_err()
        || tokio::fs::set_permissions(&temp.path, old_permissions)
            .await
            .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    // Only now, so that a slow upload keeps nobody else from saving.
    let writer = file_lock(&found.path);
    let _writer = writer.lock().await;
    let allowed = match db
        .can_change_column(&found.table, found.key.clone(), &found.column)
        .await
    {
        Ok(allowed) => allowed,
        Err(failure) => {
            tracing::error!(reason = %format!("{failure:#}"), "could not ask whether a file field may still be changed");
            return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
        }
    };
    if !allowed {
        return error(StatusCode::FORBIDDEN, "read_only");
    }
    let Some((_, now_meta)) = open_regular(&workspace, &value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    if version_of(&now_meta) != old_version {
        return error(StatusCode::PRECONDITION_FAILED, "changed");
    }
    let Some((parent, name)) = open_parent(&workspace, &value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    if rename_into(&parent, &name, &temp.path).is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    temp.kept = true;
    let Some((_, new_meta)) = open_regular(&workspace, &value) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    };
    shared.tell(Notice::Changed);
    json_ok(json!({ "version": version_of(&new_meta) }))
}
fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 200
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
        && !name.trim().is_empty()
}
async fn post_file(
    State(shared): State<Arc<Shared>>,
    Extension(folder): Extension<Option<PathBuf>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let (_, _db, workspace) = match open(&shared, &headers, folder, asked.protocol).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let Some(name) = asked.name.filter(|name| valid_name(name)) else {
        return error(StatusCode::UNPROCESSABLE_ENTITY, "bad_name");
    };
    let Some(len) = content_length(&headers) else {
        return error(StatusCode::LENGTH_REQUIRED, "length_required");
    };
    if !has_room(&workspace, len) {
        return error(StatusCode::INSUFFICIENT_STORAGE, "full");
    }
    let mut temp = match new_temp(&workspace).await {
        Ok(temp) => temp,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
    };
    let _busy = hold_file();
    if let Err(status) = write_body(body, len, &mut temp.file, &workspace).await {
        let code = match status {
            StatusCode::BAD_REQUEST => "bad_body",
            StatusCode::REQUEST_TIMEOUT => "slow_body",
            StatusCode::INSUFFICIENT_STORAGE => "full",
            _ => "failed",
        };
        return error(status, code);
    }
    if temp.file.flush().await.is_err() || temp.file.sync_all().await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    let files = workspace.join(FILES_FOLDER);
    if tokio::fs::create_dir_all(&files).await.is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    let mut made = None;
    for _ in 0..8 {
        let folder: String = rand::rng()
            .sample_iter(&Alphanumeric)
            .take(12)
            .map(char::from)
            .collect();
        let path = files.join(&folder);
        match tokio::fs::create_dir(&path).await {
            Ok(()) => {
                made = Some((folder, path));
                break;
            }
            Err(failure) if failure.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
        }
    }
    let Some((folder, place)) = made else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    };
    if tokio::fs::rename(&temp.path, place.join(&name))
        .await
        .is_err()
    {
        let _ = tokio::fs::remove_dir(&place).await;
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    temp.kept = true;
    let Ok(meta) = fs::metadata(place.join(&name)) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    };
    json_ok(json!({ "value": format!("{folder}/{name}"), "version": version_of(&meta) }))
}
