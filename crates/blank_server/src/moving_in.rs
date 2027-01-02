//! A business moving into a machine: the bytes arrive in a private folder beside the
//! workspace until they are unpacked and put in its place.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Extension, Router,
    body::{Body, Bytes},
    extract::{Path as AxumPath, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use blank_db::{CopyError, CopyProgress, CopyStop, CopyUse, restore_copy};
use blank_protocol::PROTOCOL_VERSION;
use futures_util::StreamExt;
use rand::{RngExt, distr::Alphanumeric};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::{
    door,
    pass::{Claims, Role},
    shared::Shared,
};

/// The most bytes one part may carry.
pub(crate) const PART_BYTES: u64 = 8 * 1024 * 1024;

/// The room kept free on the disk around a move.
const ROOM: u64 = 2 * 1024 * 1024 * 1024;

/// How long a part may bring nothing before it is over.
const STILL: Duration = Duration::from_secs(60);

/// What a move is as this server keeps it between requests.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Meta {
    pub id: String,
    pub bytes: u64,
    pub sha256: String,
    pub sub: String,
    pub email: String,
    pub name: Option<String>,
    pub phase: String,
    #[serde(default)]
    pub error: Option<String>,
    /// Where the old workspace is kept beside this one on a person's computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// The copy file this move was made from on a person's computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The id of the person's wish to open this copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wish: Option<String>,
}

/// One unpacking still under way.
struct Restoring {
    id: String,
    stop: CopyStop,
}

/// The folder beside the workspace where one move is kept.
pub(crate) struct Moving {
    pub(crate) shared: Arc<Shared>,
    pub(crate) state_dir: PathBuf,
    pub(crate) install_dir: PathBuf,
    pub(crate) moving_dir: PathBuf,
    pub(crate) control: Mutex<()>,
    pub(crate) upload: tokio::sync::Mutex<()>,
    start_gate: tokio::sync::Mutex<()>,
    restoring: Mutex<Option<Restoring>>,
    restore_done: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

/// The folder beside `state_dir` where a move is kept.
pub(crate) fn moving_dir_of(state_dir: &Path) -> PathBuf {
    let mut raw = state_dir.as_os_str().to_os_string();
    raw.push(".moving");
    PathBuf::from(raw)
}

pub(crate) fn load_meta(moving_dir: &Path) -> std::io::Result<Option<Meta>> {
    match fs::read(moving_dir.join("state.json")) {
        Ok(bytes) => {
            let meta = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
            Ok(Some(meta))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn save_meta(moving_dir: &Path, meta: &Meta) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(meta).map_err(std::io::Error::other)?;
    let temp = moving_dir.join("state.json.tmp");
    let _ = fs::remove_file(&temp);
    write_private(&temp, &bytes)?;
    fs::rename(&temp, moving_dir.join("state.json"))?;
    sync_dir(moving_dir);
    Ok(())
}

impl Moving {
    pub(crate) fn new(shared: Arc<Shared>, state_dir: PathBuf, install_dir: PathBuf) -> Moving {
        Moving {
            moving_dir: moving_dir_of(&state_dir),
            shared,
            state_dir,
            install_dir,
            control: Mutex::new(()),
            upload: tokio::sync::Mutex::new(()),
            start_gate: tokio::sync::Mutex::new(()),
            restoring: Mutex::new(None),
            restore_done: Mutex::new(None),
        }
    }

    pub(crate) fn save(&self, meta: &Meta) -> std::io::Result<()> {
        save_meta(&self.moving_dir, meta)
    }

    /// Makes the moving folder empty and private.
    pub(crate) fn reset_dir(&self) -> std::io::Result<()> {
        let _ = fs::remove_dir_all(&self.moving_dir);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true);
        builder.create(&self.moving_dir)
    }

    pub(crate) async fn holds(&self) -> Result<bool, Response> {
        let Some(db) = self.shared.database() else {
            return Err(error(StatusCode::SERVICE_UNAVAILABLE, "opening"));
        };
        match crate::packing::workspace_holds(&self.state_dir, &db).await {
            Ok(found) => Ok(found),
            Err(why) => {
                tracing::error!(reason = %format!("{why:#}"), "could not ask whether the workspace holds anything");
                Err(error(StatusCode::INTERNAL_SERVER_ERROR, "failed"))
            }
        }
    }

    pub(crate) fn load(&self) -> std::io::Result<Option<Meta>> {
        load_meta(&self.moving_dir)
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.control
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// What the address asks for in its query.
#[derive(Deserialize)]
pub(crate) struct Asked {
    pub protocol: Option<u32>,
    #[serde(default)]
    pub from: Option<u64>,
}

/// The route's body that starts a move.
#[derive(Deserialize)]
struct StartAsk {
    bytes: u64,
    sha256: String,
}

/// The routes for a business moving in.
pub(crate) fn routes(moving: Arc<Moving>) -> Router<Arc<Shared>> {
    Router::new()
        .route("/move-in", post(start))
        .route("/move-in/{id}", get(status_of).put(upload))
        .route("/move-in/{id}/open", post(open))
        .layer(Extension(moving))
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

/// Takes the next bytes of a move and keeps what arrived even when a part breaks off.
async fn upload(
    State(shared): State<Arc<Shared>>,
    Extension(moving): Extension<Arc<Moving>>,
    AxumPath(id): AxumPath<String>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(response) = owner(&shared, &headers, asked.protocol).await {
        return response;
    }
    if shared.database().is_none() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "opening");
    }
    let Some(len) = content_length(&headers) else {
        return error(StatusCode::LENGTH_REQUIRED, "length_required");
    };
    if len > PART_BYTES {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "too_large");
    }
    let Some(from) = asked.from else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let _upload = moving.upload.lock().await;
    let _busy = crate::files_web::hold_file();
    let copy_path = moving.moving_dir.join("copy");
    {
        let _control = moving.lock();
        let meta = match moving.load() {
            Ok(Some(meta)) if meta.id == id => meta,
            _ => return error(StatusCode::NOT_FOUND, "no_move"),
        };
        let have = copy_length(&copy_path);
        if meta.phase != "arriving" || from != have {
            return error_with(
                StatusCode::CONFLICT,
                json!({"error": "elsewhere", "have": have}),
            );
        }
        if have.saturating_add(len) > meta.bytes {
            return error(StatusCode::BAD_REQUEST, "bad_request");
        }
    }
    let mut file = match tokio::fs::OpenOptions::new()
        .write(true)
        .append(true)
        .open(&copy_path)
        .await
    {
        Ok(file) => file,
        Err(_) => return error(StatusCode::NOT_FOUND, "no_move"),
    };
    let mut stream = body.into_data_stream();
    let mut total = 0u64;
    loop {
        let next = match tokio::time::timeout(STILL, stream.next()).await {
            Ok(next) => next,
            Err(_) => {
                let _ = file.flush().await;
                return error(StatusCode::REQUEST_TIMEOUT, "slow");
            }
        };
        let Some(chunk) = next else {
            break;
        };
        let Ok(chunk) = chunk else {
            let _ = file.flush().await;
            return error(StatusCode::BAD_REQUEST, "bad_body");
        };
        total = total.saturating_add(chunk.len() as u64);
        if total > len {
            let _ = file.flush().await;
            return error(StatusCode::BAD_REQUEST, "bad_body");
        }
        if file.write_all(&chunk).await.is_err() {
            let _ = file.flush().await;
            return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
        }
    }
    let _ = file.flush().await;
    drop(file);
    if total != len {
        return error(StatusCode::BAD_REQUEST, "bad_body");
    }
    json_ok(json!({"have": copy_length(&copy_path)}))
}

fn error_with(status: StatusCode, value: Value) -> Response {
    let body = value.to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// Begins unpacking a move whose bytes are all there.
async fn open(
    State(shared): State<Arc<Shared>>,
    Extension(moving): Extension<Arc<Moving>>,
    AxumPath(id): AxumPath<String>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = owner(&shared, &headers, asked.protocol).await {
        return response;
    }
    let _start = moving.start_gate.lock().await;
    let phase = {
        let _control = moving.lock();
        match moving.load() {
            Ok(Some(meta)) if meta.id == id => meta.phase,
            _ => return error(StatusCode::NOT_FOUND, "no_move"),
        }
    };
    match phase.as_str() {
        "arriving" => {}
        "unpacking" | "checking" | "ready" | "swapping" | "placed" | "open" => {
            return accepted();
        }
        _ => return error(StatusCode::CONFLICT, "failed"),
    }
    let holds = match moving.holds().await {
        Ok(holds) => holds,
        Err(response) => return response,
    };
    let meta = {
        let _control = moving.lock();
        let mut meta = match moving.load() {
            Ok(Some(meta)) if meta.id == id => meta,
            _ => return error(StatusCode::NOT_FOUND, "no_move"),
        };
        match meta.phase.as_str() {
            "arriving" => {}
            "unpacking" | "checking" | "ready" | "swapping" | "placed" | "open" => {
                return accepted();
            }
            _ => return error(StatusCode::CONFLICT, "failed"),
        }
        if holds {
            fail_move_locked(&moving, &mut meta, "not_empty");
            return error(StatusCode::CONFLICT, "not_empty");
        }
        let have = copy_length(&moving.moving_dir.join("copy"));
        if have != meta.bytes {
            return error_with(
                StatusCode::CONFLICT,
                json!({"error": "elsewhere", "have": have}),
            );
        }
        meta.phase = "unpacking".to_string();
        meta.error = None;
        if moving.save(&meta).is_err() {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
        }
        meta
    };
    let stop = CopyStop::new();
    let (done, finished) = tokio::sync::oneshot::channel();
    {
        *moving.restoring.lock().unwrap() = Some(Restoring {
            id: meta.id.clone(),
            stop: stop.clone(),
        });
        *moving.restore_done.lock().unwrap() = Some(finished);
    }
    let task_moving = moving.clone();
    let done_id = meta.id.clone();
    tokio::task::spawn_blocking(move || {
        run_restore(task_moving.clone(), meta, stop);
        {
            let mut slot = task_moving.restoring.lock().unwrap();
            if slot.as_ref().is_some_and(|job| job.id == done_id) {
                *slot = None;
            }
        }
        let _ = done.send(());
    });
    accepted()
}

fn accepted() -> Response {
    (
        StatusCode::ACCEPTED,
        [(header::CONTENT_TYPE, "application/json")],
        "{}",
    )
        .into_response()
}

/// Unpacks a move's copy into the prepared workspace and checks it came back whole.
fn run_restore(moving: Arc<Moving>, meta: Meta, stop: CopyStop) {
    let _busy = crate::files_web::hold_file();
    if let Err(code) = check_copy(&moving, &meta) {
        fail_move(&moving, &meta.id, code);
        return;
    }
    let copy = moving.moving_dir.join("copy");
    let prepared = moving.moving_dir.join("prepared");
    let free = free_bytes(&moving.moving_dir).unwrap_or(u64::MAX);
    if free <= ROOM {
        fail_move(&moving, &meta.id, "full");
        return;
    }
    let low = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let monitor = {
        let dir = moving.moving_dir.clone();
        let stop = stop.clone();
        let low = low.clone();
        let done = done.clone();
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                if free_bytes(&dir).is_some_and(|free| free < ROOM) {
                    low.store(true, Ordering::SeqCst);
                    stop.stop();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    let progress_moving = moving.clone();
    let id = meta.id.clone();
    let restored = restore_copy(
        &copy,
        &prepared,
        &moving.install_dir,
        free - ROOM,
        &stop,
        CopyUse::Move,
        |progress| {
            if matches!(progress, CopyProgress::Checking) {
                update_phase(&progress_moving, &id, "checking");
            }
        },
    );
    done.store(true, Ordering::SeqCst);
    let _ = monitor.join();
    if let Err(error) = restored {
        let code = if low.load(Ordering::SeqCst)
            && matches!(error, CopyError::Stopped | CopyError::Failed(_))
        {
            "full"
        } else {
            error_code(&error)
        };
        fail_move(&moving, &meta.id, code);
        return;
    }
    let Some(db) = moving.shared.database() else {
        fail_move(&moving, &meta.id, "failed");
        return;
    };
    match crate::packing::workspace_holds_blocking(&moving.state_dir, &db) {
        Ok(false) => {}
        Ok(true) => {
            fail_move(&moving, &meta.id, "not_empty");
            return;
        }
        Err(_) => {
            fail_move(&moving, &meta.id, "failed");
            return;
        }
    }
    let mut ready = false;
    {
        let _control = moving.lock();
        if let Ok(Some(mut current)) = moving.load()
            && current.id == meta.id
        {
            current.phase = "ready".to_string();
            current.error = None;
            ready = moving.save(&current).is_ok();
        }
    }
    if ready {
        moving.shared.request_stop();
    }
}

fn update_phase(moving: &Moving, id: &str, phase: &str) {
    let _control = moving.lock();
    if let Ok(Some(mut meta)) = moving.load()
        && meta.id == id
    {
        meta.phase = phase.to_string();
        let _ = moving.save(&meta);
    }
}

pub(crate) fn error_code(error: &CopyError) -> &'static str {
    match error {
        CopyError::NewerFormat { .. } | CopyError::NewerBlank { .. } => "newer",
        CopyError::TooLarge { .. } => "full",
        CopyError::Stopped | CopyError::Failed(_) => "failed",
        _ => "damaged",
    }
}

fn check_copy(moving: &Moving, meta: &Meta) -> Result<(), &'static str> {
    check_copy_file(&moving.moving_dir.join("copy"), meta)
}

pub(crate) fn check_copy_file(copy: &Path, meta: &Meta) -> Result<(), &'static str> {
    let length = fs::metadata(copy).map(|meta| meta.len()).unwrap_or(0);
    if length != meta.bytes {
        return Err("damaged");
    }
    let Ok(mut file) = fs::File::open(copy) else {
        return Err("damaged");
    };
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = match file.read(&mut buffer) {
            Ok(read) => read,
            Err(_) => return Err("damaged"),
        };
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
    if !meta.sha256.eq_ignore_ascii_case(&sha256) {
        return Err("damaged");
    }
    Ok(())
}

/// Puts a prepared workspace in place of `state_dir` before the server opens anything. A
/// machine that loses power between any two steps goes on where it stood on its next start.
pub(crate) fn recover(state_dir: &Path) -> anyhow::Result<Option<Meta>> {
    recover_with(state_dir, false)
}

/// Puts a copy in place of a person's workspace, keeping any old workspace that is still
/// waiting in the moving folder.
pub(crate) fn recover_local(state_dir: &Path) -> anyhow::Result<Option<Meta>> {
    recover_with(state_dir, true)
}

fn recover_with(state_dir: &Path, local: bool) -> anyhow::Result<Option<Meta>> {
    let dir = moving_dir_of(state_dir);
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut meta = match load_meta(&dir) {
        Ok(Some(meta)) => meta,
        Ok(None) => {
            if local && !crate::local_copy::rescue_old(state_dir) {
                return Ok(None);
            }
            let _ = fs::remove_dir_all(&dir);
            return Ok(None);
        }
        Err(_) => {
            if local {
                if !crate::local_copy::rescue_old(state_dir) {
                    return Ok(None);
                }
                let _ = fs::remove_dir_all(&dir);
            }
            return Ok(None);
        }
    };
    match meta.phase.as_str() {
        "arriving" => {
            clean_temps(&dir);
            Ok(None)
        }
        "unpacking" | "checking" => {
            if dir.join("prepared").is_dir() {
                meta.phase = "ready".to_string();
                meta.error = None;
                save_meta(&dir, &meta)?;
                Ok(if swap_in_with(state_dir, &dir, &mut meta, local)? {
                    Some(meta)
                } else {
                    None
                })
            } else {
                meta.phase = "arriving".to_string();
                meta.error = None;
                save_meta(&dir, &meta)?;
                clean_temps(&dir);
                Ok(None)
            }
        }
        "ready" | "swapping" => {
            let prepared = dir.join("prepared");
            if prepared.exists() || (local && dir.join("old").exists()) {
                Ok(if swap_in_with(state_dir, &dir, &mut meta, local)? {
                    Some(meta)
                } else {
                    None
                })
            } else if meta.phase == "swapping" && state_dir.exists() {
                meta.phase = "placed".to_string();
                save_meta(&dir, &meta)?;
                Ok(Some(meta))
            } else {
                meta.phase = "failed".to_string();
                meta.error = Some("failed".to_string());
                let _ = save_meta(&dir, &meta);
                if local && !crate::local_copy::rescue_old(state_dir) {
                    return Ok(None);
                }
                cleanup_unused(&dir);
                Ok(None)
            }
        }
        "placed" => Ok(Some(meta)),
        "rolling_back" => {
            rollback_dirs_with(state_dir, &dir, &mut meta, local)?;
            Ok(None)
        }
        "open" | "failed" => {
            if local && !crate::local_copy::rescue_old(state_dir) {
                return Ok(None);
            }
            cleanup_unused(&dir);
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn swap_in_with(
    state_dir: &Path,
    dir: &Path,
    meta: &mut Meta,
    local: bool,
) -> anyhow::Result<bool> {
    let prepared = dir.join("prepared");
    let old = dir.join("old");
    if meta.phase != "swapping" {
        meta.phase = "swapping".to_string();
        save_meta(dir, meta)?;
    }
    if prepared.exists() {
        if local {
            if old.exists() {
                if state_dir.exists() {
                    crate::local_copy::take_over_app_files(state_dir, &old);
                    crate::local_copy::dispose_workspace(state_dir)?;
                }
            } else if state_dir.exists() {
                rename_wait(state_dir, &old)?;
                sync_parent(state_dir);
            }
        } else if state_dir.exists() {
            remove_path(&old);
            rename_wait(state_dir, &old)?;
            sync_parent(state_dir);
        }
        rename_wait(&prepared, state_dir)?;
        sync_parent(state_dir);
        meta.phase = "placed".to_string();
        meta.error = None;
        save_meta(dir, meta)?;
        Ok(true)
    } else if local && old.exists() {
        if state_dir.exists() && state_dir.join("data").is_dir() {
            meta.phase = "placed".to_string();
            meta.error = None;
            save_meta(dir, meta)?;
            return Ok(true);
        }
        if state_dir.exists() {
            crate::local_copy::take_over_app_files(state_dir, &old);
            crate::local_copy::dispose_workspace(state_dir)?;
        }
        rename_wait(&old, state_dir)?;
        sync_parent(state_dir);
        meta.phase = "failed".to_string();
        meta.error = Some("failed".to_string());
        let _ = save_meta(dir, meta);
        cleanup_unused(dir);
        Ok(false)
    } else if state_dir.exists() {
        meta.phase = "placed".to_string();
        meta.error = None;
        save_meta(dir, meta)?;
        Ok(true)
    } else {
        if old.exists() {
            rename_wait(&old, state_dir)?;
            sync_parent(state_dir);
        }
        meta.phase = "failed".to_string();
        meta.error = Some("failed".to_string());
        let _ = save_meta(dir, meta);
        cleanup_unused(dir);
        Ok(false)
    }
}

fn rollback_dirs_with(
    state_dir: &Path,
    dir: &Path,
    meta: &mut Meta,
    local: bool,
) -> anyhow::Result<()> {
    let old = dir.join("old");
    let bad = dir.join("bad");
    if meta.phase != "rolling_back" {
        meta.phase = "rolling_back".to_string();
        save_meta(dir, meta)?;
    }
    if old.exists() {
        if state_dir.exists() {
            remove_path(&bad);
            rename_wait(state_dir, &bad)?;
            sync_parent(state_dir);
        }
        rename_wait(&old, state_dir)?;
        sync_parent(state_dir);
    }
    if local && bad.exists() && bad.join("data").exists() {
        let dest = crate::local_copy::unique_before(state_dir);
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match rename_wait(&bad, &dest) {
            Ok(()) => sync_parent(&dest),
            Err(error) => {
                tracing::error!(%error, "the failed workspace could not be kept beside the old one");
            }
        }
    } else {
        remove_path(&bad);
    }
    meta.phase = "failed".to_string();
    meta.error = Some("failed".to_string());
    save_meta(dir, meta)?;
    cleanup_unused(dir);
    Ok(())
}

pub(crate) fn cleanup_unused(dir: &Path) {
    remove_path(&dir.join("old"));
    remove_path(&dir.join("bad"));
    remove_path(&dir.join("prepared"));
    remove_path(&dir.join("copy"));
    clean_temps(dir);
}

fn clean_temps(dir: &Path) {
    let _ = fs::remove_file(dir.join("state.json.tmp"));
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(".prepared.restore-")
            {
                remove_path(&entry.path());
            }
        }
    }
}

/// Renames `from` to `to`, trying again for a few seconds when a file in the folder is
/// still held open.
pub(crate) fn rename_wait(from: &Path, to: &Path) -> std::io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error)
                if Instant::now() < deadline
                    && (error.kind() == std::io::ErrorKind::PermissionDenied
                        || error.kind() == std::io::ErrorKind::Interrupted
                        || matches!(error.raw_os_error(), Some(5) | Some(32) | Some(33))) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
}

pub(crate) fn remove_path(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

pub(crate) fn sync_parent(path: &Path) {
    if let Some(parent) = path.parent().filter(|path| !path.as_os_str().is_empty()) {
        sync_dir(parent);
    }
}

/// Remembers that the prepared workspace is now the business that is open here.
pub(crate) fn opened(state_dir: &Path, meta: &Meta) -> anyhow::Result<()> {
    let dir = moving_dir_of(state_dir);
    let mut current = load_meta(&dir)?.unwrap_or_else(|| meta.clone());
    if current.id != meta.id {
        return Ok(());
    }
    current.phase = "open".to_string();
    current.error = None;
    save_meta(&dir, &current)?;
    cleanup_unused(&dir);
    Ok(())
}

/// Puts the empty workspace back after a moved-in business could not be opened, and marks
/// the move failed.
pub(crate) fn rollback(state_dir: &Path, meta: &Meta) -> anyhow::Result<()> {
    let dir = moving_dir_of(state_dir);
    let mut current = load_meta(&dir)?.unwrap_or_else(|| meta.clone());
    if current.id != meta.id {
        return Ok(());
    }
    rollback_dirs_with(state_dir, &dir, &mut current, false)
}

/// Puts the old workspace back after a copy on a person's computer could not be opened, and
/// marks the move failed.
pub(crate) fn rollback_local(state_dir: &Path, meta: &Meta) -> anyhow::Result<()> {
    let dir = moving_dir_of(state_dir);
    let mut current = load_meta(&dir)?.unwrap_or_else(|| meta.clone());
    if current.id != meta.id {
        return Ok(());
    }
    rollback_dirs_with(state_dir, &dir, &mut current, true)
}

/// Puts an old workspace that is still waiting in the moving folder back into place when
/// the workspace folder is missing, ending the move failed so no later start switches.
pub(crate) fn restore_old(state_dir: &Path) -> anyhow::Result<()> {
    let dir = moving_dir_of(state_dir);
    let old = dir.join("old");
    if !old.exists() || state_dir.join("data").exists() {
        return Ok(());
    }
    if state_dir.exists() {
        crate::local_copy::take_over_app_files(state_dir, &old);
    }
    let mut meta =
        load_meta(&dir)?.ok_or_else(|| anyhow::anyhow!("the moved workspace has no state"))?;
    rollback_dirs_with(state_dir, &dir, &mut meta, true)
}

/// Gives up on a move, removes what it unpacked and its copy, and says why it failed.
fn fail_move(moving: &Moving, id: &str, code: &str) {
    let _control = moving.lock();
    let Ok(Some(mut meta)) = moving.load() else {
        return;
    };
    if meta.id != id {
        return;
    }
    fail_move_locked(moving, &mut meta, code);
}

fn fail_move_locked(moving: &Moving, meta: &mut Meta, code: &str) {
    if matches!(
        meta.phase.as_str(),
        "ready" | "swapping" | "placed" | "rolling_back" | "open"
    ) {
        return;
    }
    fail_meta(&moving.moving_dir, meta, code);
}

/// Gives up on a move in `dir`, removes what it unpacked and its copy, and says why.
pub(crate) fn fail_meta(dir: &Path, meta: &mut Meta, code: &str) {
    let _ = fs::remove_dir_all(dir.join("prepared"));
    let _ = fs::remove_file(dir.join("copy"));
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(".prepared.restore-")
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    meta.phase = "failed".to_string();
    meta.error = Some(code.to_string());
    let _ = save_meta(dir, meta);
}

/// Makes a file with mode 0600 and writes `bytes` to it.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Makes the folder's entries durable on disk.
fn sync_dir(path: &Path) {
    if let Ok(dir) = fs::File::open(path) {
        let _ = dir.sync_all();
    }
}

/// How many bytes are free on the disk at `path`.
pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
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

fn has_room(state_dir: &Path, bytes: u64) -> bool {
    free_bytes(state_dir).is_none_or(|free| free >= bytes.saturating_mul(2).saturating_add(ROOM))
}

pub(crate) fn fresh_id() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

fn valid_sha(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Starts a move, or gives the same one back when asked with the same numbers.
async fn start(
    State(shared): State<Arc<Shared>>,
    Extension(moving): Extension<Arc<Moving>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let claims = match owner(&shared, &headers, asked.protocol).await {
        Ok(claims) => claims,
        Err(response) => return response,
    };
    let Ok(ask) = serde_json::from_slice::<StartAsk>(&body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    if !valid_sha(&ask.sha256) {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    }
    if shared.database().is_none() {
        return error(StatusCode::SERVICE_UNAVAILABLE, "opening");
    }
    let _start = moving.start_gate.lock().await;
    if let Some(meta) = moving.load().ok().flatten()
        && meta.bytes == ask.bytes
        && meta.sha256.eq_ignore_ascii_case(&ask.sha256)
        && meta.phase == "open"
    {
        return json_ok(json!({
            "move": meta.id,
            "have": meta.bytes,
            "part_bytes": PART_BYTES,
        }));
    }
    match moving.holds().await {
        Ok(true) => {
            if let Some(meta) = moving.load().ok().flatten()
                && meta.bytes == ask.bytes
                && meta.sha256.eq_ignore_ascii_case(&ask.sha256)
                && meta.phase == "open"
            {
                return json_ok(json!({
                    "move": meta.id,
                    "have": meta.bytes,
                    "part_bytes": PART_BYTES,
                }));
            }
            return error(StatusCode::CONFLICT, "not_empty");
        }
        Ok(false) => {}
        Err(response) => return response,
    }
    let mut stopping = false;
    let mut done = None;
    {
        let _control = moving.lock();
        if let Some(mut meta) = moving.load().ok().flatten()
            && meta.bytes == ask.bytes
            && meta.sha256.eq_ignore_ascii_case(&ask.sha256)
        {
            if meta.phase == "open" {
                return json_ok(json!({
                    "move": meta.id,
                    "have": meta.bytes,
                    "part_bytes": PART_BYTES,
                }));
            }
            if meta.phase == "failed" {
                if !has_room(&moving.state_dir, ask.bytes) {
                    return error(StatusCode::INSUFFICIENT_STORAGE, "full");
                }
                if moving.reset_dir().is_err()
                    || write_private(&moving.moving_dir.join("copy"), &[]).is_err()
                {
                    return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
                }
                meta.phase = "arriving".to_string();
                meta.error = None;
                if moving.save(&meta).is_err() {
                    return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
                }
                return json_ok(json!({
                    "move": meta.id,
                    "have": 0,
                    "part_bytes": PART_BYTES,
                }));
            }
            let have = copy_length(&moving.moving_dir.join("copy"));
            return json_ok(json!({
                "move": meta.id,
                "have": have,
                "part_bytes": PART_BYTES,
            }));
        }
        if let Some(job) = moving.restoring.lock().unwrap().as_ref() {
            job.stop.stop();
            stopping = true;
            done = moving.restore_done.lock().unwrap().take();
        }
    }
    if stopping {
        let Some(done) = done else {
            return error(StatusCode::SERVICE_UNAVAILABLE, "opening");
        };
        if tokio::time::timeout(Duration::from_secs(30), done)
            .await
            .is_err()
        {
            return error(StatusCode::SERVICE_UNAVAILABLE, "opening");
        }
    }
    let _control = moving.lock();
    if !has_room(&moving.state_dir, ask.bytes) {
        return error(StatusCode::INSUFFICIENT_STORAGE, "full");
    }
    if moving.reset_dir().is_err() || write_private(&moving.moving_dir.join("copy"), &[]).is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    let meta = Meta {
        id: fresh_id(),
        bytes: ask.bytes,
        sha256: ask.sha256.to_ascii_lowercase(),
        sub: claims.sub,
        email: claims.email,
        name: claims.name,
        phase: "arriving".to_string(),
        error: None,
        before: None,
        source: None,
        wish: None,
    };
    if moving.save(&meta).is_err() {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "failed");
    }
    json_ok(json!({
        "move": meta.id,
        "have": 0,
        "part_bytes": PART_BYTES,
    }))
}

fn error(status: StatusCode, code: &str) -> Response {
    let body = json!({ "error": code }).to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn json_ok(value: Value) -> Response {
    let body = value.to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

/// Lets only the owner with this protocol version in.
async fn owner(
    shared: &Arc<Shared>,
    headers: &HeaderMap,
    protocol: Option<u32>,
) -> Result<Claims, Response> {
    let visitor = door::let_in(shared, headers).await.map_err(refusal)?;
    if visitor.claims.role != Role::Admin {
        return Err(error(StatusCode::FORBIDDEN, "forbidden"));
    }
    if protocol != Some(PROTOCOL_VERSION) {
        return Err(error(StatusCode::UPGRADE_REQUIRED, "wrong_protocol"));
    }
    Ok(visitor.claims)
}

fn refusal(status: StatusCode) -> Response {
    let code = match status {
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        _ => "refused",
    };
    error(status, code)
}

fn copy_length(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// Says where a move stands.
async fn status_of(
    State(shared): State<Arc<Shared>>,
    Extension(moving): Extension<Arc<Moving>>,
    AxumPath(id): AxumPath<String>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = owner(&shared, &headers, asked.protocol).await {
        return response;
    }
    let _control = moving.lock();
    let meta = match moving.load() {
        Ok(Some(meta)) if meta.id == id => meta,
        Ok(_) => return error(StatusCode::NOT_FOUND, "no_move"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
    };
    let body = match meta.phase.as_str() {
        "arriving" => json!({
            "step": "arriving",
            "have": copy_length(&moving.moving_dir.join("copy")),
        }),
        "unpacking" => json!({"step": "unpacking"}),
        "checking" | "ready" | "swapping" | "placed" | "rolling_back" => {
            json!({"step": "checking"})
        }
        "open" => json!({"step": "open"}),
        "failed" => json!({
            "step": "failed",
            "error": meta.error.as_deref().unwrap_or("failed"),
        }),
        _ => json!({"step": "failed", "error": "failed"}),
    };
    json_ok(body)
}
