//! The newest export of a business, kept for an hour for the owner to download.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use blank_protocol::ExportReady;
use rand::{RngExt, distr::Alphanumeric};

use crate::shared;

/// How long an export is kept.
const KEPT_FOR: Duration = Duration::from_secs(60 * 60);

/// The export a machine keeps now, if any.
#[derive(Clone, Default)]
pub(crate) struct Exports(Arc<Inner>);

#[derive(Default)]
struct Inner {
    kept: Mutex<Option<Kept>>,
}

struct Kept {
    id: String,
    path: PathBuf,
    bytes: u64,
    made_at: String,
    expires: Instant,
}

impl Exports {
    /// Keeps the export at `path` in place of the older one, which is removed. A download
    /// that already opened the older file goes on to its end.
    pub(crate) fn publish(&self, path: PathBuf, bytes: u64, made_at: String) -> ExportReady {
        let id: String = rand::rng()
            .sample_iter(&Alphanumeric)
            .take(43)
            .map(char::from)
            .collect();
        let expires = Instant::now() + KEPT_FOR;
        let old = {
            let mut kept = self.0.kept.lock().unwrap();
            kept.replace(Kept {
                id: id.clone(),
                path: path.clone(),
                bytes,
                made_at: made_at.clone(),
                expires,
            })
        };
        if let Some(old) = old {
            let _ = fs::remove_file(old.path);
        }
        let inner = self.0.clone();
        let expiring = id.clone();
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::spawn(async move {
                tokio::time::sleep(KEPT_FOR).await;
                let removed = {
                    let mut kept = inner.kept.lock().unwrap();
                    match kept.as_ref() {
                        Some(current)
                            if current.id == expiring && Instant::now() >= current.expires =>
                        {
                            kept.take()
                        }
                        _ => None,
                    }
                };
                if let Some(removed) = removed {
                    let _ = fs::remove_file(removed.path);
                }
            });
        }
        ExportReady {
            export: id,
            bytes,
            made_at,
        }
    }

    /// The file an export id names, when it has not been replaced or kept too long.
    pub(crate) fn lookup(&self, id: &str) -> Option<(PathBuf, u64)> {
        let kept = self.0.kept.lock().unwrap();
        let kept = kept.as_ref()?;
        if !shared::same(id.as_bytes(), kept.id.as_bytes()) {
            return None;
        }
        if Instant::now() >= kept.expires {
            return None;
        }
        Some((kept.path.clone(), kept.bytes))
    }

    /// Forgets the kept export and removes its file.
    pub(crate) fn clear(&self) {
        let kept = self.0.kept.lock().unwrap().take();
        if let Some(kept) = kept {
            let _ = fs::remove_file(kept.path);
        }
    }

    /// Where the kept export is, while there is one.
    pub(crate) fn kept_path(&self) -> Option<PathBuf> {
        self.0
            .kept
            .lock()
            .unwrap()
            .as_ref()
            .map(|kept| kept.path.clone())
    }
}
