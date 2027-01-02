//! Packing a business to move it to Cloud, and checking whether it holds anything yet.

use std::{
    fs,
    io::Read,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use blank_core::TurnState;
use blank_db::{CopyError, CopyKind, CopyStop, Database, WhatsAppBy};
use blank_protocol::{Failure, HoldsState, Packed, code};
use sha2::{Digest, Sha256};

use crate::shared::{Nudge, Shared};

/// How long a request that runs gets to end once a pack begins.
const PACK_GRACE: Duration = Duration::from_secs(120);

/// How long a request that runs gets to stop after it is told to.
const STOP_GRACE: Duration = Duration::from_secs(30);

/// The copy file a pack makes in the workspace's folder.
const MOVING_FILE: &str = "moving.blank";

/// How often a pack looks whether the running request has ended.
const WATCH_STEP: Duration = Duration::from_millis(100);

/// Whether anything of the business is in the workspace yet.
pub(crate) async fn workspace_holds(state_dir: &Path, db: &Database) -> anyhow::Result<bool> {
    if has_files(state_dir) {
        return Ok(true);
    }
    if db.has_approved_change().await? || has_whatsapp(db).await? {
        return Ok(true);
    }
    Ok(db
        .org_schema()
        .await?
        .iter()
        .any(|item| matches!(item.kind.as_str(), "table" | "view" | "materialized view")))
}

/// Whether anything of the business is in the workspace yet, on a thread that may block.
pub(crate) fn workspace_holds_blocking(state_dir: &Path, db: &Database) -> anyhow::Result<bool> {
    if has_files(state_dir) {
        return Ok(true);
    }
    db.block_on(async {
        if db.has_approved_change().await? || has_whatsapp(db).await? {
            return Ok(true);
        }
        Ok(db
            .org_schema()
            .await?
            .iter()
            .any(|item| matches!(item.kind.as_str(), "table" | "view" | "materialized view")))
    })
}

/// Whether a WhatsApp number was ever connected, so that there are chats to lose.
async fn has_whatsapp(db: &Database) -> anyhow::Result<bool> {
    Ok(!db.whatsapp_numbers(WhatsAppBy::Blank).await?.is_empty())
}

/// Whether the workspace's files folder holds any file, in any folder under it.
fn has_files(state_dir: &Path) -> bool {
    fn walk(dir: &Path) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    if walk(&path) {
                        return true;
                    }
                }
                Ok(_) | Err(_) => return true,
            }
        }
        false
    }
    walk(&state_dir.join(blank_core::file_field::FILES_FOLDER))
}

/// Whether the workspace holds anything yet, and the time zone this server works in.
pub(crate) async fn holds(shared: &Shared, db: &Database) -> Result<HoldsState, Failure> {
    let state_dir = shared.folder().ok_or_else(not_open)?;
    let holds = workspace_holds(state_dir, db).await.map_err(failed)?;
    Ok(HoldsState {
        holds,
        time_zone: db.time_zone().to_string(),
    })
}

/// Freezes the business, waits for the AI to end its request and makes a copy file of the
/// whole business in the workspace's folder.
pub(crate) async fn pack_up(shared: &Arc<Shared>, db: &Database) -> Result<Packed, Failure> {
    let state_dir = shared.folder().ok_or_else(not_open)?.to_path_buf();
    let _packing = shared.packing_lock().await;
    shared.start_moving().await;
    wait_for_ai(shared, db).await?;
    shared.scheduled.rests().await;

    let target = state_dir.join(MOVING_FILE);
    let copy_db = db.clone();
    let copy_target = target.clone();
    let stop = CopyStop::new();
    let manifest = tokio::task::spawn_blocking(move || {
        copy_db.make_copy(&copy_target, CopyKind::Full, &stop, |_| {})
    })
    .await
    .map_err(|_| Failure::new(code::FAILED, "The copy thread stopped.".to_string()))?
    .map_err(|error| Failure::new(code::FAILED, plain_copy_error(&error).to_string()))?;

    let measured = target.clone();
    let (bytes, sha256) = tokio::task::spawn_blocking(move || measure(&measured))
        .await
        .map_err(|_| Failure::new(code::FAILED, "The copy file could not be read.".to_string()))?
        .map_err(|error| Failure::new(code::FAILED, format!("{error:#}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o600));
    }
    Ok(Packed {
        path: target.display().to_string(),
        bytes,
        sha256,
        files: manifest.files.count,
        files_from: manifest.files_from,
    })
}

/// Lets the business work again and removes the copy file a pack made.
pub(crate) async fn carry_on(shared: &Arc<Shared>) -> Result<(), Failure> {
    let _packing = shared.packing_lock().await;
    shared.stop_moving();
    if let Some(state_dir) = shared.folder() {
        match fs::remove_file(state_dir.join(MOVING_FILE)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(reason = %format!("{error}"), "the moving copy file could not be removed");
            }
        }
    }
    shared.nudge(Nudge::Work);
    Ok(())
}

/// Waits for the request that runs to end, stopping it as the Stop button does after two
/// minutes.
async fn wait_for_ai(shared: &Shared, db: &Database) -> Result<(), Failure> {
    let deadline = Instant::now() + PACK_GRACE;
    loop {
        let Some(id) = running_turn(db).await? else {
            return Ok(());
        };
        if Instant::now() >= deadline {
            tracing::info!(
                turn = id,
                "a running request is told to stop so the business can move"
            );
            shared.nudge(Nudge::Stop(id));
            let stop_by = Instant::now() + STOP_GRACE;
            loop {
                if running_turn(db).await?.is_none() {
                    return Ok(());
                }
                if Instant::now() >= stop_by {
                    return Err(Failure::new(
                        code::FAILED,
                        "The request under way could not be stopped.".to_string(),
                    ));
                }
                tokio::time::sleep(WATCH_STEP).await;
            }
        }
        tokio::time::sleep(WATCH_STEP).await;
    }
}

/// The request that runs now, when one does.
async fn running_turn(db: &Database) -> Result<Option<i64>, Failure> {
    let turns = db.turns(0).await.map_err(failed)?;
    Ok(turns
        .iter()
        .find(|turn| turn.state == TurnState::Running)
        .map(|turn| turn.id))
}

/// The length and SHA-256 of a file, in lower-case hex.
fn measure(path: &Path) -> anyhow::Result<(u64, String)> {
    let bytes = fs::metadata(path)?.len();
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let sha256 = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((bytes, sha256))
}

/// The failure for a copy that could not be made, in plain words.
pub(crate) fn plain_copy_error(error: &CopyError) -> &'static str {
    crate::backup::plain_copy_error(error)
}

/// The failure that says the workspace is not open.
fn not_open() -> Failure {
    Failure::new(code::NOT_OPEN, "The workspace is not open.".to_string())
}

/// The failure that says the server could not do what was asked, and why.
fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}
