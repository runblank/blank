//! Packing a business to move it to Cloud, and checking whether it holds anything yet.

use std::{fs, path::Path, sync::Arc};

use blank_db::Database;
use blank_protocol::{Failure, HoldsState, code};

use crate::shared::{Nudge, Shared};

/// Whether anything of the business is in the workspace yet.
pub(crate) async fn workspace_holds(state_dir: &Path, db: &Database) -> anyhow::Result<bool> {
    if has_files(state_dir) {
        return Ok(true);
    }
    if db.has_approved_change().await? {
        return Ok(true);
    }
    Ok(db
        .org_schema()
        .await?
        .iter()
        .any(|item| matches!(item.kind.as_str(), "table" | "view" | "materialized view")))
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

/// Lets the business work again and removes the copy file a pack made.
pub(crate) async fn carry_on(shared: &Arc<Shared>) -> Result<(), Failure> {
    let _packing = shared.packing_lock().await;
    shared.stop_moving();
    if let Some(state_dir) = shared.folder() {
        match fs::remove_file(state_dir.join("moving.blank")) {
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

/// The failure that says the workspace is not open.
fn not_open() -> Failure {
    Failure::new(code::NOT_OPEN, "The workspace is not open.".to_string())
}

/// The failure that says the server could not do what was asked, and why.
fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}
