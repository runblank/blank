//! Opening a copy of a business on a person's own computer, in place of what is here.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use blank_db::{CopyError, CopyProgress, CopyStop, Database, DbConfig, restore_copy};
use sha2::{Digest, Sha256};

use crate::moving_in::{self, Meta};

/// The room kept free on the disk while a copy opens on a person's computer.
const LOCAL_ROOM: u64 = 512 * 1024 * 1024;

/// App files of the old workspace that stay where the app needs them after a copy opens.
const KEPT_FILES: [&str; 3] = ["sign_in.json", "look", "blank.open"];

/// The folder beside `state_dir` where the old workspace is kept when a copy opens.
fn before_path(state_dir: &Path) -> PathBuf {
    let parent = state_dir
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = state_dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("workspace");
    unique_path(parent.join(format!("{name} before {}", now_text())))
}

/// A free folder name beside the workspace for a folder that is moved aside.
pub(crate) fn unique_before(state_dir: &Path) -> PathBuf {
    unique_path(before_path(state_dir))
}

/// `path`, with a number added when another folder already has its name.
fn unique_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("workspace");
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut number = 2u32;
    loop {
        let candidate = parent.join(format!("{name} {number}"));
        if !candidate.exists() {
            return candidate;
        }
        number += 1;
    }
}

/// The date and time as the folder beside a workspace says it.
fn now_text() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_date(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}.{:02}.{:02}",
        time / 3600,
        (time % 3600) / 60,
        time % 60
    )
}

/// The year, month and day of a count of days since 1970.
fn civil_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (year + i64::from(month <= 2), month, day)
}

/// Copies the app's own files of the old workspace into the new one where they are missing.
fn ensure_app_files(dir: &Path, state_dir: &Path) {
    for name in KEPT_FILES {
        let from = dir.join("old").join(name);
        let to = state_dir.join(name);
        if from.is_file()
            && !to.exists()
            && let Err(error) = fs::copy(&from, &to)
        {
            tracing::warn!(%error, file = name, "an app file could not be kept across a copy");
        }
    }
}

/// The account kept in the old workspace, as the owner of the copy that opens here.
fn kept_account(state_dir: &Path) -> (String, String, Option<String>) {
    let Some(account) = blank_account::KeptAccount::load(state_dir.join(blank_account::KEPT_FILE))
        .and_then(|kept| kept.account())
    else {
        return (String::new(), String::new(), None);
    };
    (account.id, account.email.unwrap_or_default(), account.name)
}

/// Saves an old workspace left in a move's folder before the folder is emptied, or puts
/// it back where the workspace goes when there is none there. Answers whether none is left
/// in the moving folder.
pub(crate) fn rescue_old(state_dir: &Path) -> bool {
    let dir = moving_in::moving_dir_of(state_dir);
    let old = dir.join("old");
    if !old.exists() {
        return true;
    }
    if !state_dir.exists() {
        return match moving_in::rename_wait(&old, state_dir) {
            Ok(()) => {
                moving_in::sync_parent(state_dir);
                true
            }
            Err(error) => {
                tracing::error!(%error, "the old workspace could not be put back");
                false
            }
        };
    }
    take_over_app_files(state_dir, &old);
    let dest = unique_path(before_path(state_dir));
    if let Some(parent) = dest.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        tracing::error!(%error, "the folder for the old workspace could not be made");
        return false;
    }
    match moving_in::rename_wait(&old, &dest) {
        Ok(()) => {
            moving_in::sync_parent(&dest);
            true
        }
        Err(error) => {
            tracing::error!(%error, "the old workspace could not be kept beside the new one");
            false
        }
    }
}

/// Empties a folder the app made, or moves it aside under a free name when it holds a
/// workspace database.
pub(crate) fn dispose_workspace(state_dir: &Path) -> std::io::Result<()> {
    if !state_dir.exists() {
        return Ok(());
    }
    if state_dir.join("data").exists() {
        let dest = unique_path(before_path(state_dir));
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        moving_in::rename_wait(state_dir, &dest)?;
        moving_in::sync_parent(&dest);
        return Ok(());
    }
    match fs::remove_dir_all(state_dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    moving_in::sync_parent(state_dir);
    Ok(())
}

/// Copies the app's own files of a folder the app remade into the workspace folder.
pub(crate) fn take_over_app_files(from: &Path, to: &Path) {
    for name in KEPT_FILES {
        let source = from.join(name);
        let dest = to.join(name);
        if source.is_file()
            && let Err(error) = fs::copy(&source, &dest)
        {
            tracing::warn!(%error, file = name, "an app file could not be taken over");
        }
    }
}

/// Resets `dir` to an empty private folder.
fn reset_private_dir(state_dir: &Path, dir: &Path) -> std::io::Result<()> {
    if !rescue_old(state_dir) {
        return Err(std::io::Error::other("the old workspace is held open"));
    }
    let _ = fs::remove_dir_all(dir);
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true);
    builder.create(dir)
}

/// Copies `from` to a private `to`, answering its length and SHA-256.
fn copy_private(from: &Path, to: &Path) -> Result<(u64, String), &'static str> {
    let mut input = fs::File::open(from).map_err(|_| "damaged")?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(to).map_err(|error| io_code(&error))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = input.read(&mut buffer).map_err(|_| "damaged")?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output
            .write_all(&buffer[..read])
            .map_err(|error| io_code(&error))?;
        total = total.saturating_add(read as u64);
    }
    output.flush().map_err(|error| io_code(&error))?;
    output.sync_all().map_err(|error| io_code(&error))?;
    let sha256: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((total, sha256))
}

/// The code for a failed write of a workspace file.
fn io_code(error: &std::io::Error) -> &'static str {
    if error.kind() == std::io::ErrorKind::StorageFull
        || matches!(error.raw_os_error(), Some(28) | Some(69))
    {
        "full"
    } else {
        "failed"
    }
}

/// The code a failed move's saved code stands for.
fn problem_code(code: &str) -> &'static str {
    match code {
        "newer" => "newer",
        "full" => "full",
        "damaged" => "damaged",
        _ => "failed",
    }
}

/// Says what phase a copy of `id` in `dir` is on.
fn update_phase_at(dir: &Path, id: &str, phase: &str) {
    if let Ok(Some(mut meta)) = crate::moving_in::load_meta(dir)
        && meta.id == id
    {
        meta.phase = phase.to_string();
        let _ = crate::moving_in::save_meta(dir, &meta);
    }
}

/// What came of getting a copy ready to open in place of the workspace on this computer.
pub(crate) enum LocalOpen {
    /// No copy is opening here.
    None,
    /// A copy is already open here.
    Open,
    /// The new workspace is in place and must be opened; the old one waits beside it.
    Placed(Box<Meta>),
    /// The copy could not be opened, with the code the app shows.
    Failed(&'static str),
    /// Opening failed and the old workspace could not be put back; open nothing.
    Broken(String),
}

/// Unpacks the copy beside the workspace and puts it in the workspace's place.
fn restore_local(state_dir: &Path, install_dir: &Path, dir: &Path, mut meta: Meta) -> LocalOpen {
    let copy = dir.join("copy");
    if let Err(code) = moving_in::check_copy_file(&copy, &meta) {
        moving_in::fail_meta(dir, &mut meta, code);
        return failed_local(state_dir, code);
    }
    let free = moving_in::free_bytes(dir).unwrap_or(u64::MAX);
    if free <= LOCAL_ROOM {
        moving_in::fail_meta(dir, &mut meta, "full");
        return failed_local(state_dir, "full");
    }
    let stop = CopyStop::new();
    let low = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let monitor = {
        let dir = dir.to_path_buf();
        let stop = stop.clone();
        let low = low.clone();
        let done = done.clone();
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                if moving_in::free_bytes(&dir).is_some_and(|free| free < LOCAL_ROOM) {
                    low.store(true, Ordering::SeqCst);
                    stop.stop();
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    let id = meta.id.clone();
    let restored = restore_copy(
        &copy,
        &dir.join("prepared"),
        install_dir,
        free - LOCAL_ROOM,
        &stop,
        |progress| {
            if matches!(progress, CopyProgress::Checking) {
                update_phase_at(dir, &id, "checking");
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
            moving_in::error_code(&error)
        };
        moving_in::fail_meta(dir, &mut meta, code);
        return failed_local(state_dir, code);
    }
    meta.phase = "ready".to_string();
    meta.error = None;
    if moving_in::save_meta(dir, &meta).is_err() {
        return failed_local(state_dir, "failed");
    }
    match moving_in::recover_local(state_dir) {
        Ok(Some(placed)) => {
            ensure_app_files(dir, state_dir);
            LocalOpen::Placed(Box::new(placed))
        }
        Ok(None) => {
            let code = moving_in::load_meta(dir)
                .ok()
                .flatten()
                .and_then(|current| current.error)
                .map(|code| problem_code(&code))
                .unwrap_or("failed");
            failed_local(state_dir, code)
        }
        Err(error) => {
            tracing::error!(reason = %format!("{error:#}"), "a copy could not be put in place");
            failed_local(state_dir, "failed")
        }
    }
}

/// Copies a person's chosen copy file beside the workspace and starts opening it there.
fn begin_local(
    state_dir: &Path,
    install_dir: &Path,
    dir: &Path,
    source: &Path,
    wish: Option<&str>,
) -> LocalOpen {
    if reset_private_dir(state_dir, dir).is_err() {
        return failed_local(state_dir, "failed");
    }
    let copy = dir.join("copy");
    let (bytes, sha256) = match copy_private(source, &copy) {
        Ok(measured) => measured,
        Err(code) => {
            let _ = fs::remove_dir_all(dir);
            return failed_local(state_dir, code);
        }
    };
    let (sub, email, name) = kept_account(state_dir);
    let before = old_workspace_holds(state_dir, install_dir).then(|| before_path(state_dir));
    let meta = Meta {
        id: moving_in::fresh_id(),
        bytes,
        sha256,
        sub,
        email,
        name,
        phase: "unpacking".to_string(),
        error: None,
        before: before.map(|path| path.to_string_lossy().into_owned()),
        source: source.to_str().map(str::to_string),
        wish: wish.map(str::to_string),
    };
    if moving_in::save_meta(dir, &meta).is_err() {
        let _ = fs::remove_dir_all(dir);
        return failed_local(state_dir, "failed");
    }
    restore_local(state_dir, install_dir, dir, meta)
}

/// Remembers that the copy is the business open here now, and puts the old workspace aside
/// or removes it when it held nothing.
pub(crate) fn opened_local(state_dir: &Path, meta: &Meta) -> anyhow::Result<()> {
    let dir = moving_in::moving_dir_of(state_dir);
    let mut current = moving_in::load_meta(&dir)?.unwrap_or_else(|| meta.clone());
    if current.id != meta.id {
        return Ok(());
    }
    current.phase = "open".to_string();
    current.error = None;
    moving_in::save_meta(&dir, &current)?;
    let old = dir.join("old");
    if old.exists() {
        let moved = if let Some(before) = current.before.clone() {
            let dest = unique_path(PathBuf::from(before));
            let prepared = match dest.parent() {
                Some(parent) => fs::create_dir_all(parent).is_ok(),
                None => true,
            };
            prepared
                && moving_in::rename_wait(&old, &dest)
                    .map(|()| {
                        moving_in::sync_parent(&dest);
                    })
                    .is_ok()
        } else {
            moving_in::remove_path(&old);
            !old.exists()
        };
        if !moved {
            tracing::error!("the old workspace could not be put aside after the copy opened");
            return Ok(());
        }
    }
    moving_in::cleanup_unused(&dir);
    Ok(())
}

/// Whether the workspace holds anything the person would miss if it were removed.
fn old_workspace_holds(state_dir: &Path, install_dir: &Path) -> bool {
    if !state_dir.exists() {
        return false;
    }
    let config = DbConfig {
        install_dir: install_dir.to_path_buf(),
        state_dir: state_dir.to_path_buf(),
        person: None,
        on_machine: false,
    };
    match Database::start(config) {
        Ok(db) => {
            let holds = crate::packing::workspace_holds_blocking(state_dir, &db).unwrap_or(true)
                || db
                    .block_on(db.lists())
                    .map_or(true, |lists| !lists.is_empty())
                || db
                    .block_on(db.pages())
                    .map_or(true, |pages| !pages.is_empty())
                || db
                    .block_on(db.proposals())
                    .map_or(true, |proposals| !proposals.is_empty())
                || db
                    .block_on(db.turns(1))
                    .map_or(true, |turns| !turns.is_empty())
                || db
                    .block_on(db.audit_log())
                    .map_or(true, |log| !log.is_empty())
                || db
                    .block_on(db.facts())
                    .map_or(true, |facts| !facts.is_empty());
            let _ = db.stop();
            holds
        }
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "the old workspace could not be checked");
            true
        }
    }
}

/// Answers a failed opening after putting an old workspace back when it is needed.
fn failed_local(state_dir: &Path, code: &'static str) -> LocalOpen {
    if let Err(error) = moving_in::restore_old(state_dir) {
        tracing::error!(reason = %format!("{error:#}"), "the old workspace could not be put back");
        return LocalOpen::Broken(format!(
            "the old workspace could not be put back: {error:#}"
        ));
    }
    LocalOpen::Failed(code)
}

/// Gets a copy ready to open in place of `state_dir` on a person's computer, or continues
/// one that an earlier start began, and gives the new workspace when it is in place.
pub(crate) fn local_prepare(
    state_dir: &Path,
    install_dir: &Path,
    copy: Option<&Path>,
    wish: Option<&str>,
) -> LocalOpen {
    let dir = moving_in::moving_dir_of(state_dir);
    if let Ok(Some(meta)) = moving_in::load_meta(&dir) {
        match meta.phase.as_str() {
            "open" => {
                let same = copy.is_none_or(|path| {
                    meta.source.as_deref() == path.to_str() && meta.wish.as_deref() == wish
                });
                if same {
                    if rescue_old(state_dir) {
                        moving_in::cleanup_unused(&dir);
                    }
                    return LocalOpen::Open;
                }
                if !rescue_old(state_dir) {
                    return failed_local(state_dir, "failed");
                }
                let _ = fs::remove_dir_all(&dir);
            }
            "failed" => {
                let same_wish = copy.is_some_and(Path::is_file)
                    && wish == meta.wish.as_deref()
                    && copy.and_then(Path::to_str) == meta.source.as_deref();
                if copy.is_some_and(Path::is_file) && !same_wish {
                    if !rescue_old(state_dir) {
                        return failed_local(state_dir, "failed");
                    }
                    let _ = fs::remove_dir_all(&dir);
                } else {
                    let code = problem_code(meta.error.as_deref().unwrap_or("failed"));
                    if !rescue_old(state_dir) {
                        return failed_local(state_dir, "failed");
                    }
                    moving_in::cleanup_unused(&dir);
                    return failed_local(state_dir, code);
                }
            }
            _ => {}
        }
    }
    match moving_in::recover_local(state_dir) {
        Ok(Some(meta)) => {
            ensure_app_files(&dir, state_dir);
            return LocalOpen::Placed(Box::new(meta));
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(reason = %format!("{error:#}"), "a copy could not be put in place");
            return failed_local(state_dir, "failed");
        }
    }
    if let Ok(Some(meta)) = moving_in::load_meta(&dir)
        && meta.phase == "failed"
    {
        let code = problem_code(meta.error.as_deref().unwrap_or("failed"));
        if !rescue_old(state_dir) {
            return failed_local(state_dir, "failed");
        }
        moving_in::cleanup_unused(&dir);
        return failed_local(state_dir, code);
    }
    if let Some(path) = copy {
        if let Ok(Some(meta)) = moving_in::load_meta(&dir)
            && dir.join("copy").is_file()
            && fs::metadata(dir.join("copy")).map(|found| found.len()).ok() == Some(meta.bytes)
        {
            return restore_local(state_dir, install_dir, &dir, meta);
        }
        if !path.is_file() {
            if !rescue_old(state_dir) {
                return failed_local(state_dir, "failed");
            }
            let _ = fs::remove_dir_all(&dir);
            return failed_local(state_dir, "damaged");
        }
        return begin_local(state_dir, install_dir, &dir, path, wish);
    }
    if let Ok(Some(meta)) = moving_in::load_meta(&dir)
        && meta.phase == "open"
    {
        if rescue_old(state_dir) {
            moving_in::cleanup_unused(&dir);
        }
        return LocalOpen::Open;
    }
    if dir.exists() && rescue_old(state_dir) {
        let _ = fs::remove_dir_all(&dir);
    }
    LocalOpen::None
}
