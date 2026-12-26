//! The account kept on disk between runs.

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::service::Account;

/// A refresh token and the account it belongs to. It has no `Debug`, so that its secrets and
/// account details are never printed by accident.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// The token that keeps the person signed in.
    refresh_token: String,
    /// The account's id as the sign-in service gives it.
    id: String,
    /// The account's email address, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    email: Option<String>,
    /// The account's name, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// One account kept in a file, or in memory when it has no file. No `Debug`, so that its
/// tokens and account details are never printed by accident.
pub struct KeptAccount {
    /// The file it lives in, or `None` when it lives only in memory.
    path: Option<PathBuf>,
    /// The account it keeps now.
    kept: Mutex<Option<Kept>>,
}

impl KeptAccount {
    /// Reads the kept account in `path`, or answers `None` when there is none that can be
    /// read.
    pub fn load(path: impl AsRef<Path>) -> Option<KeptAccount> {
        let path = path.as_ref().to_path_buf();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {
                tracing::warn!("the kept account file could not be read");
                return None;
            }
        };
        match serde_json::from_str::<Kept>(&text) {
            Ok(kept) if !kept.refresh_token.is_empty() && !kept.id.is_empty() => {
                Some(KeptAccount {
                    path: Some(path),
                    kept: Mutex::new(Some(kept)),
                })
            }
            _ => {
                tracing::warn!("the kept account file could not be read");
                None
            }
        }
    }

    /// An empty kept account that keeps its file at `path`.
    pub fn at(path: impl AsRef<Path>) -> KeptAccount {
        KeptAccount {
            path: Some(path.as_ref().to_path_buf()),
            kept: Mutex::new(None),
        }
    }

    /// An empty kept account that lives only in memory and is written to no file.
    pub fn in_memory() -> KeptAccount {
        KeptAccount {
            path: None,
            kept: Mutex::new(None),
        }
    }

    /// Keeps the account and its refresh token in memory and in its file, writing the file
    /// whole and privately. Answers any error writing the file.
    pub fn keep(&self, refresh_token: String, account: Account) -> std::io::Result<()> {
        let kept = Kept {
            refresh_token,
            id: account.id,
            email: account.email,
            name: account.name,
        };
        let written = match &self.path {
            Some(path) => write_kept(path, &kept),
            None => Ok(()),
        };
        *self.kept.lock().unwrap() = Some(kept);
        written
    }

    /// The kept account, when there is one.
    pub fn account(&self) -> Option<Account> {
        self.kept.lock().unwrap().as_ref().map(|kept| Account {
            id: kept.id.clone(),
            email: kept.email.clone(),
            name: kept.name.clone(),
        })
    }

    /// The kept account's refresh token, when there is one.
    pub fn refresh_token(&self) -> Option<String> {
        self.kept
            .lock()
            .unwrap()
            .as_ref()
            .map(|kept| kept.refresh_token.clone())
    }

    /// Forgets the kept account and removes its file.
    pub fn forget(&self) {
        self.kept.lock().unwrap().take();
        if let Some(path) = &self.path
            && let Err(error) = std::fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("the kept account file could not be removed");
        }
    }
}

/// Writes the kept account to `path` whole, through a file only its owner can read, and
/// replaces any earlier one whole.
fn write_kept(path: &Path, kept: &Kept) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(kept).map_err(std::io::Error::other)?;
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("sign_in.json");
    std::fs::create_dir_all(folder)?;
    let temp = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}
