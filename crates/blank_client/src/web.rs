//! Carrying files and small questions over HTTPS to a machine, or to the store.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::line::Reason;

/// A method a small question, a send or a fetch asks with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
    Head,
}

/// How long a connection may take and how long without a byte counts as a break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    /// How long connecting to the address may take.
    pub connect: Duration,
    /// How long without a byte counts as a break, sending or receiving.
    pub silent: Duration,
}

impl Default for Timeouts {
    fn default() -> Timeouts {
        Timeouts {
            connect: Duration::from_secs(10),
            silent: Duration::from_secs(60),
        }
    }
}

/// A handle that asks a transfer to end and leave nothing half-written behind. Cheap to
/// clone.
#[derive(Clone, Debug, Default)]
pub struct Stop {
    stopped: Arc<AtomicBool>,
}

impl Stop {
    /// A stop that has not been asked yet.
    pub fn new() -> Stop {
        Stop::default()
    }

    /// Asks the transfer to end within a second.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Whether the transfer was asked to end.
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

/// Why carrying something over HTTPS did not get through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebError {
    /// The address could not be reached, or the line broke and did not come back.
    NoConnection,
    /// The machine is still opening; wait this many seconds.
    Starting { retry_after: u64 },
    /// The line is over for a reason waiting does not heal.
    Over(Reason),
    /// The server refused, with its status and its code when it gave one.
    Refused { status: u16, code: String },
    /// The transfer was asked to stop.
    Stopped,
    /// The disk on this computer is full.
    Full,
    /// The disk on this computer would not take the file.
    WriteFailed,
    /// What came was not the file that was promised.
    WrongFile,
    /// A small question's answer was larger than Blank reads.
    TooBig,
    /// Anything else, such as an answer that was not JSON.
    Other,
}
