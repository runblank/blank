//! How signing in to Blank stands, the attempts under way and the kept account.

use std::{path::PathBuf, sync::Mutex};

use blank_account::{Account, KeptAccount, Service, Started};
use blank_protocol::{AccountStanding, Method, SignInService, call};

/// The file the kept account lives in, in the workspace's folder.
const KEPT_FILE: &str = blank_account::KEPT_FILE;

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

/// What the sign-in state holds now.
struct State {
    /// How signing in stands now.
    standing: AccountStanding,
    /// The attempt that waits for the browser, if one does.
    attempt: Option<Attempt>,
    /// The kept account, when someone is signed in and it was read or written.
    kept: Option<KeptAccount>,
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
            (Some(_), Some(folder)) => KeptAccount::load(folder.join(KEPT_FILE)),
            _ => None,
        };
        let standing = if service.is_none() {
            AccountStanding::NotAsked
        } else if let Some(kept) = &kept {
            let (email, name) = kept
                .account()
                .map(|account| (account.email, account.name))
                .unwrap_or((None, None));
            AccountStanding::SignedIn { email, name }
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

    /// The kept account, when there is one.
    pub(crate) fn kept(&self) -> Option<KeptAccount> {
        self.state.lock().unwrap().kept.clone()
    }

    /// Keeps the account and its refresh token in memory and in the workspace's folder.
    pub(crate) fn keep(&self, refresh_token: String, account: Account) -> std::io::Result<()> {
        let mut state = self.state.lock().unwrap();
        let kept = state.kept.clone().unwrap_or_else(|| match &self.folder {
            Some(folder) => KeptAccount::at(folder.join(KEPT_FILE)),
            None => KeptAccount::in_memory(),
        });
        state.kept = Some(kept.clone());
        kept.keep(refresh_token, account)
    }

    /// The kept account, when there is one.
    pub(crate) fn account(&self) -> Option<blank_db::Account> {
        self.kept()
            .and_then(|kept| kept.account())
            .map(|account| blank_db::Account {
                id: account.id,
                email: account.email,
                name: account.name,
            })
    }

    /// The kept account's refresh token, when there is one.
    pub(crate) fn refresh_token(&self) -> Option<String> {
        self.kept().and_then(|kept| kept.refresh_token())
    }

    /// Forgets the kept account and the attempt that waits, and removes the kept file.
    pub(crate) fn forget(&self) {
        let kept = {
            let mut state = self.state.lock().unwrap();
            state.attempt.take();
            state.kept.take()
        };
        if let Some(kept) = kept {
            kept.forget();
        } else if let Some(folder) = &self.folder
            && let Err(error) = std::fs::remove_file(folder.join(KEPT_FILE))
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("the kept account file could not be removed");
        }
    }
}
