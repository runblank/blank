//! Talking to the service and the store that holds a machine's copies.

use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::Notify;

/// How long one request may stand still before it counts as failed.
pub(crate) const REQUEST_WAIT: Duration = Duration::from_secs(60);

/// Tells work that is under way to stop.
#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<StopInner>);

#[derive(Default)]
struct StopInner {
    stopped: AtomicBool,
    wake: Notify,
}

impl Stop {
    /// A fresh stop that has not been told to stop.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Tells work that is under way to stop.
    pub(crate) fn stop(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        self.0.wake.notify_waiters();
    }

    /// Whether it was told to stop.
    pub(crate) fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    /// Waits until it is told to stop, and returns at once when it already was.
    pub(crate) async fn wait(&self) {
        if self.is_stopped() {
            return;
        }
        let woken = self.0.wake.notified();
        if self.is_stopped() {
            return;
        }
        woken.await;
    }
}

/// Why a request to the service or the store did not give what it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoreError {
    /// The work was told to stop.
    Stopped,
    /// The service or store could not be reached.
    Unreachable,
    /// A request stood still for too long.
    TimedOut,
    /// The service or store answered and refused.
    Refused,
    /// The answer did not have the promised shape.
    BadAnswer,
    /// The service no longer has the upload under way.
    UploadGone,
    /// A part could not be sent.
    PartFailed,
    /// The copy file could not be read or written on this computer.
    Local,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Stopped => "the work was stopped",
            Self::Unreachable => "the service could not be reached",
            Self::TimedOut => "the service took too long to answer",
            Self::Refused => "the service refused the request",
            Self::BadAnswer => "the service answered something unexpected",
            Self::UploadGone => "the upload was no longer there",
            Self::PartFailed => "a part of the copy could not be sent",
            Self::Local => "the copy file could not be read or written",
        })
    }
}

/// A request that failed for now and may be tried again.
pub(crate) fn again(error: StoreError) -> bool {
    matches!(
        error,
        StoreError::Unreachable | StoreError::Refused | StoreError::BadAnswer
    )
}

/// Waits a little before trying again, giving up when told to stop.
pub(crate) async fn pause(stop: &Stop, wait: Duration) -> Result<(), StoreError> {
    tokio::select! {
        _ = stop.wait() => Err(StoreError::Stopped),
        () = tokio::time::sleep(wait) => Ok(()),
    }
}

/// Whether an address may be spoken to: HTTPS, or loopback HTTP for a stand-in.
pub(crate) fn allowed_address(address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => true,
        "http" => {
            matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
                && url.port().is_some()
        }
        _ => false,
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The client for one machine's service, with the file its secret lives in.
pub(crate) struct Store {
    address: String,
    secret_file: PathBuf,
    http: reqwest::Client,
}

impl Store {
    /// A client for the service at `address`, whose secret is in `secret_file`.
    pub(crate) fn new(address: String, secret_file: PathBuf) -> Store {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_WAIT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Store {
            address,
            secret_file,
            http,
        }
    }

    /// The machine's own secret, read fresh from its file.
    fn secret(&self) -> Result<String, StoreError> {
        let secret = fs::read_to_string(&self.secret_file).map_err(|_| StoreError::Refused)?;
        let secret = secret.trim().to_string();
        if secret.is_empty() {
            return Err(StoreError::Refused);
        }
        Ok(secret)
    }

    /// One service address, when the service may be spoken to there.
    fn url(&self, path: &str) -> Result<String, StoreError> {
        let url = format!("{}{}", self.address.trim_end_matches('/'), path);
        if !blank_account::allowed(&url) {
            return Err(StoreError::Refused);
        }
        Ok(url)
    }

    /// Sends a request, giving up when told to stop or when it stands still too long.
    async fn send(
        &self,
        stop: &Stop,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, StoreError> {
        tokio::select! {
            _ = stop.wait() => Err(StoreError::Stopped),
            result = request.send() => result.map_err(|error| {
                if error.is_timeout() {
                    StoreError::TimedOut
                } else {
                    StoreError::Unreachable
                }
            }),
        }
    }

    /// Reads a response body, giving up when told to stop.
    async fn body(&self, stop: &Stop, response: reqwest::Response) -> Result<Vec<u8>, StoreError> {
        tokio::select! {
            _ = stop.wait() => Err(StoreError::Stopped),
            result = response.bytes() => result.map(|bytes| bytes.to_vec()).map_err(|error| {
                if error.is_timeout() {
                    StoreError::TimedOut
                } else {
                    StoreError::Unreachable
                }
            }),
        }
    }
}
