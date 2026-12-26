//! The account kept on disk between runs.

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::service::{Account, Broken, Service};

/// How long before an access token's stated life ends the kept account renews it.
const RENEW_MARGIN: u64 = 60;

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

/// Why the kept account could not hand out an access token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessError {
    /// The person must sign in again.
    SignInAgain,
    /// The sign-in service could not be reached.
    Unreachable,
}

/// What the kept account holds now.
#[derive(Default)]
struct State {
    /// The account it keeps, when there is one.
    kept: Option<Kept>,
    /// The last access token handed out, when it may be fresh still.
    access: Option<CachedAccess>,
    /// Counts changes to the account and to the cached token.
    generation: u64,
}

/// An access token held until the service's stated life runs out.
struct CachedAccess {
    /// The access token.
    token: String,
    /// Until when it may still be handed out, or `None` when it is good for that call only.
    fresh_until: Option<Instant>,
}

/// One account kept in a file, or in memory when it has no file. Cheap to clone; no
/// `Debug`, so that its tokens and account details are never printed by accident.
#[derive(Clone)]
pub struct KeptAccount {
    inner: Arc<Inner>,
}

/// What clones of a kept account share.
struct Inner {
    /// The file it lives in, or `None` when it lives only in memory.
    path: Option<PathBuf>,
    /// The account it keeps now.
    state: Mutex<State>,
    /// Held while a renewal is under way, so several callers cause one renewal.
    renewing: AsyncMutex<()>,
}

impl KeptAccount {
    fn new(path: Option<PathBuf>, kept: Option<Kept>) -> KeptAccount {
        KeptAccount {
            inner: Arc::new(Inner {
                path,
                state: Mutex::new(State {
                    kept,
                    ..State::default()
                }),
                renewing: AsyncMutex::new(()),
            }),
        }
    }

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
                Some(KeptAccount::new(Some(path), Some(kept)))
            }
            _ => {
                tracing::warn!("the kept account file could not be read");
                None
            }
        }
    }

    /// An empty kept account that keeps its file at `path`.
    pub fn at(path: impl AsRef<Path>) -> KeptAccount {
        KeptAccount::new(Some(path.as_ref().to_path_buf()), None)
    }

    /// An empty kept account that lives only in memory and is written to no file.
    pub fn in_memory() -> KeptAccount {
        KeptAccount::new(None, None)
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
        let written = match &self.inner.path {
            Some(path) => write_kept(path, &kept),
            None => Ok(()),
        };
        let mut state = self.inner.state.lock().unwrap();
        state.kept = Some(kept);
        state.access = None;
        state.generation += 1;
        written
    }

    /// The kept account, when there is one.
    pub fn account(&self) -> Option<Account> {
        self.inner
            .state
            .lock()
            .unwrap()
            .kept
            .as_ref()
            .map(|kept| Account {
                id: kept.id.clone(),
                email: kept.email.clone(),
                name: kept.name.clone(),
            })
    }

    /// The kept account's refresh token, when there is one.
    pub fn refresh_token(&self) -> Option<String> {
        self.inner
            .state
            .lock()
            .unwrap()
            .kept
            .as_ref()
            .map(|kept| kept.refresh_token.clone())
    }

    /// Replaces the kept refresh token with `next` and writes the kept account again.
    pub fn replace_refresh(&self, next: &str) {
        let mut state = self.inner.state.lock().unwrap();
        let Some(kept) = state.kept.as_mut() else {
            return;
        };
        if kept.refresh_token == next {
            return;
        }
        kept.refresh_token = next.to_string();
        if let Some(path) = &self.inner.path
            && let Err(error) = write_kept(path, kept)
        {
            tracing::warn!(reason = %error, "the kept account could not be written");
        }
    }

    /// Forgets the kept account and removes its file.
    pub fn forget(&self) {
        {
            let mut state = self.inner.state.lock().unwrap();
            state.kept = None;
            state.access = None;
            state.generation += 1;
        }
        if let Some(path) = &self.inner.path
            && let Err(error) = std::fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("the kept account file could not be removed");
        }
    }

    /// Hands out an access token for the kept account, renewing when it is no longer fresh.
    /// A new refresh token is written before the new access token is used.
    pub async fn access_token(&self, service: &Service) -> Result<String, AccessError> {
        let seen = self.inner.state.lock().unwrap().generation;
        let _renewing = self.inner.renewing.lock().await;
        {
            let state = self.inner.state.lock().unwrap();
            if let Some(access) = &state.access
                && (state.generation != seen
                    || access
                        .fresh_until
                        .is_some_and(|until| Instant::now() < until))
            {
                return Ok(access.token.clone());
            }
        }
        let refresh = self
            .inner
            .state
            .lock()
            .unwrap()
            .kept
            .as_ref()
            .map(|kept| kept.refresh_token.clone());
        let Some(refresh) = refresh else {
            return Err(AccessError::SignInAgain);
        };
        match service.refresh(&refresh).await {
            Ok(renewal) => {
                let mut state = self.inner.state.lock().unwrap();
                let Some(kept) = state.kept.as_mut() else {
                    return Err(AccessError::SignInAgain);
                };
                if kept.refresh_token != refresh {
                    return Err(AccessError::SignInAgain);
                }
                if let Some(next) = renewal.refresh {
                    kept.refresh_token = next;
                    if let Some(path) = &self.inner.path
                        && let Err(error) = write_kept(path, kept)
                    {
                        tracing::warn!(reason = %error, "the kept account could not be written");
                    }
                }
                let fresh_until = renewal.expires_in.map(|seconds| {
                    Instant::now() + Duration::from_secs(seconds.saturating_sub(RENEW_MARGIN))
                });
                state.access = Some(CachedAccess {
                    token: renewal.access.clone(),
                    fresh_until,
                });
                state.generation += 1;
                Ok(renewal.access)
            }
            Err(Broken::InvalidGrant) => {
                self.forget();
                Err(AccessError::SignInAgain)
            }
            Err(Broken::Refused) => Err(AccessError::SignInAgain),
            Err(Broken::Unreachable) => Err(AccessError::Unreachable),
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
