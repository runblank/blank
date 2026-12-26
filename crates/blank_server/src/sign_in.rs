//! How signing in to Blank stands, the attempts under way and the kept account.

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use blank_account::{Service, Started};
use blank_protocol::{AccountStanding, Method, SignInService, call};
use serde::{Deserialize, Serialize};

/// The file the kept account lives in, in the workspace's folder.
const KEPT_FILE: &str = "sign_in.json";

/// One sign-in attempt that waits for the browser to come back. It has no `Debug`, so that
/// its secrets are never printed by accident.
pub(crate) struct Attempt {
    /// The PKCE verifier the token trade needs.
    pub(crate) verifier: String,
    /// The state the callback must bring back.
    pub(crate) state: String,
    /// The address the browser comes back to.
    pub(crate) redirect: String,
}

/// The account kept so that a person signs in once per computer. It has no `Debug`, so
/// that the refresh token, email and name are never printed by accident.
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

/// What the sign-in state holds now.
struct State {
    /// How signing in stands now.
    standing: AccountStanding,
    /// The attempt that waits for the browser, if one does.
    attempt: Option<Attempt>,
    /// The kept account, when someone is signed in and it was read or written.
    kept: Option<Kept>,
}

/// The server's sign-in state.
pub(crate) struct SignIn {
    /// The client for the sign-in service, or `None` when no sign-in is asked for.
    service: Option<Service>,
    /// The workspace's folder, where the kept account lives.
    folder: Option<PathBuf>,
    /// How signing in stands and the attempt that waits.
    state: Mutex<State>,
}

impl SignIn {
    /// A server that asks for no sign-in with `None`, or one that asks with `service`. A
    /// kept account in `folder` signs the person in at once.
    pub(crate) fn new(service: Option<SignInService>, folder: Option<PathBuf>) -> SignIn {
        let service = service.map(|service| Service::new(service.issuer, service.client));
        let kept = match (&service, &folder) {
            (Some(_), Some(folder)) => read_kept(folder),
            _ => None,
        };
        let standing = if service.is_none() {
            AccountStanding::NotAsked
        } else if let Some(kept) = &kept {
            AccountStanding::SignedIn {
                email: kept.email.clone(),
                name: kept.name.clone(),
            }
        } else {
            AccountStanding::SignedOut { failed: None }
        };
        SignIn {
            service,
            folder,
            state: Mutex::new(State {
                standing,
                attempt: None,
                kept,
            }),
        }
    }

    /// The client for the sign-in service, when this server asks for sign-in.
    pub(crate) fn service(&self) -> Option<&Service> {
        self.service.as_ref()
    }

    /// How signing in stands.
    pub(crate) fn standing(&self) -> AccountStanding {
        self.state.lock().unwrap().standing.clone()
    }

    /// Whether `method` is refused because this server asks for sign-in and nobody is
    /// signed in. Only the calls about the server, signing in, the AI's set-up and
    /// Settings are answered then; every other call is refused by default.
    pub(crate) fn refuses(&self, method: &str) -> bool {
        if self.service.is_none() {
            return false;
        }
        let state = self.state.lock().unwrap();
        if matches!(state.standing, AccountStanding::SignedIn { .. }) {
            return false;
        }
        !matches!(
            method,
            call::Status::NAME
                | call::Ais::NAME
                | call::PickAi::NAME
                | call::Look::NAME
                | call::SignInBegin::NAME
                | call::SignInFinish::NAME
                | call::SignOut::NAME
                | call::SetUp::NAME
                | call::StopSetUp::NAME
                | call::Settings::NAME
                | call::SetAi::NAME
        )
    }

    /// Keeps `standing` as how signing in stands and says whether it changed.
    pub(crate) fn set_standing(&self, standing: AccountStanding) -> bool {
        let mut state = self.state.lock().unwrap();
        let changed = state.standing != standing;
        state.standing = standing;
        changed
    }

    /// Remembers an attempt that waits, replacing any earlier one.
    pub(crate) fn remember(&self, started: Started, redirect: String) {
        self.state.lock().unwrap().attempt = Some(Attempt {
            verifier: started.verifier,
            state: started.state,
            redirect,
        });
    }

    /// Takes the waiting attempt when `shown` is its state, compared without stopping at
    /// the first byte that differs. A wrong state leaves the attempt waiting.
    pub(crate) fn take_attempt(&self, shown: &str) -> Option<Attempt> {
        let mut state = self.state.lock().unwrap();
        let attempt = state.attempt.as_ref()?;
        if !crate::shared::same(shown.as_bytes(), attempt.state.as_bytes()) {
            return None;
        }
        state.attempt.take()
    }

    /// Keeps the account and its refresh token in memory and in the workspace's folder.
    pub(crate) fn keep(
        &self,
        refresh_token: String,
        account: blank_account::Account,
    ) -> std::io::Result<()> {
        let kept = Kept {
            refresh_token,
            id: account.id,
            email: account.email,
            name: account.name,
        };
        let written = match &self.folder {
            Some(folder) => write_kept(folder, &kept),
            None => Ok(()),
        };
        self.state.lock().unwrap().kept = Some(kept);
        written
    }

    /// The kept account, when there is one.
    pub(crate) fn account(&self) -> Option<blank_db::Account> {
        self.state
            .lock()
            .unwrap()
            .kept
            .as_ref()
            .map(|kept| blank_db::Account {
                id: kept.id.clone(),
                email: kept.email.clone(),
                name: kept.name.clone(),
            })
    }

    /// The kept account's refresh token, when there is one.
    pub(crate) fn refresh_token(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap()
            .kept
            .as_ref()
            .map(|kept| kept.refresh_token.clone())
    }

    /// Replaces the kept refresh token with `next` and writes the kept account again.
    pub(crate) fn replace_refresh(&self, next: &str) {
        let mut state = self.state.lock().unwrap();
        let Some(kept) = state.kept.as_mut() else {
            return;
        };
        if kept.refresh_token == next {
            return;
        }
        kept.refresh_token = next.to_string();
        if let Some(folder) = &self.folder
            && write_kept(folder, kept).is_err()
        {
            tracing::warn!("the kept account could not be written");
        }
    }

    /// Forgets the kept account and the attempt that waits, and removes the kept file.
    pub(crate) fn forget(&self) {
        {
            let mut state = self.state.lock().unwrap();
            state.kept.take();
            state.attempt.take();
        }
        if let Some(folder) = &self.folder {
            let path = folder.join(KEPT_FILE);
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!("the kept account file could not be removed");
            }
        }
    }
}

/// Reads the kept account from `folder`, or `None` when there is none that can be read.
fn read_kept(folder: &Path) -> Option<Kept> {
    let path = folder.join(KEPT_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            tracing::warn!("the kept account file could not be read");
            return None;
        }
    };
    match serde_json::from_str::<Kept>(&text) {
        Ok(kept) if !kept.refresh_token.is_empty() && !kept.id.is_empty() => Some(kept),
        _ => {
            tracing::warn!("the kept account file could not be read");
            None
        }
    }
}

/// Writes the kept account to `folder` whole, through a file only its owner can read, and
/// replaces any earlier one whole.
fn write_kept(folder: &Path, kept: &Kept) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(kept).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(folder)?;
    let path = folder.join(KEPT_FILE);
    let temp = folder.join(format!(".{KEPT_FILE}.{}.tmp", std::process::id()));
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
        std::fs::rename(&temp, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}
