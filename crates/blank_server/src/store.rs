//! Talking to the service and the store that holds a machine's copies.

use std::{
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
