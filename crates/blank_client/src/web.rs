//! Carrying files and small questions over HTTPS to a machine, or to the store.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::Value;

use crate::line::{Reason, Waits};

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

/// What a server answered to a small question or a send.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// The HTTP status.
    pub status: u16,
    /// The version of the thing the answer names, when it gave one.
    pub etag: Option<String>,
    /// The methods the server allows, when it said.
    pub allow: Option<String>,
    /// The JSON body, when there was one.
    pub json: Option<Value>,
}

/// A small question to a machine: at most 1 MiB comes back.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The method to ask with.
    pub method: Method,
    /// The path on the machine, beginning with a slash.
    pub path: String,
    /// The query pairs, which the call percent-encodes.
    pub query: Vec<(String, String)>,
    /// Extra headers such as `If-Match`.
    pub headers: Vec<(String, String)>,
    /// A JSON body, when there is one.
    pub body: Option<Value>,
    /// How long connecting and waiting for a byte may take.
    pub timeouts: Timeouts,
    /// A way to stop the question.
    pub stop: Stop,
}

impl Ask {
    /// A question with `method` to `path` and nothing else.
    pub fn new(method: Method, path: &str) -> Ask {
        Ask {
            method,
            path: path.to_string(),
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
            timeouts: Timeouts::default(),
            stop: Stop::new(),
        }
    }

    /// A GET question to `path`.
    pub fn get(path: &str) -> Ask {
        Ask::new(Method::Get, path)
    }

    /// A POST question to `path`.
    pub fn post(path: &str) -> Ask {
        Ask::new(Method::Post, path)
    }

    /// Adds one query pair, which the call percent-encodes.
    pub fn query(mut self, name: &str, value: &str) -> Ask {
        self.query.push((name.to_string(), value.to_string()));
        self
    }

    /// Adds one header such as `If-Match`.
    pub fn header(mut self, name: &str, value: &str) -> Ask {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Sets the JSON body.
    pub fn json(mut self, body: Value) -> Ask {
        self.body = Some(body);
        self
    }

    /// Sets how long connecting and waiting for a byte may take.
    pub fn timeouts(mut self, timeouts: Timeouts) -> Ask {
        self.timeouts = timeouts;
        self
    }

    /// Sets the handle that stops the question.
    pub fn stop(mut self, stop: Stop) -> Ask {
        self.stop = stop;
        self
    }
}

/// Sending a file, or a stretch of one, from disk as it goes.
#[derive(Clone)]
pub struct SendFile {
    /// The method to send with.
    pub method: Method,
    /// The path on the machine, beginning with a slash.
    pub path: String,
    /// The query pairs, which the call percent-encodes.
    pub query: Vec<(String, String)>,
    /// Extra headers such as `If-Match`.
    pub headers: Vec<(String, String)>,
    /// The file to read from.
    pub file: PathBuf,
    /// Where the stretch begins in the file.
    pub from: u64,
    /// The exact number of bytes to send.
    pub length: u64,
    /// How long connecting and waiting for a byte may take.
    pub timeouts: Timeouts,
    /// A way to stop the send.
    pub stop: Stop,
    /// Called with bytes done and bytes in all, at most ten times a second and once at
    /// the end.
    pub progress: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>,
}

impl SendFile {
    /// A send of `length` bytes of `file`, beginning at `from`.
    pub fn new(
        method: Method,
        path: &str,
        file: impl Into<PathBuf>,
        from: u64,
        length: u64,
    ) -> SendFile {
        SendFile {
            method,
            path: path.to_string(),
            query: Vec::new(),
            headers: Vec::new(),
            file: file.into(),
            from,
            length,
            timeouts: Timeouts::default(),
            stop: Stop::new(),
            progress: None,
        }
    }

    /// Adds one query pair, which the call percent-encodes.
    pub fn query(mut self, name: &str, value: &str) -> SendFile {
        self.query.push((name.to_string(), value.to_string()));
        self
    }

    /// Adds one header such as `If-Match`.
    pub fn header(mut self, name: &str, value: &str) -> SendFile {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Sets how long connecting and waiting for a byte may take.
    pub fn timeouts(mut self, timeouts: Timeouts) -> SendFile {
        self.timeouts = timeouts;
        self
    }

    /// Sets the handle that stops the send.
    pub fn stop(mut self, stop: Stop) -> SendFile {
        self.stop = stop;
        self
    }

    /// Sets what hears how far the send is.
    pub fn progress(mut self, report: impl Fn(u64, u64) + Send + Sync + 'static) -> SendFile {
        self.progress = Some(Arc::new(report));
        self
    }
}

/// What fetching a file answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The file was fetched whole and moved into place.
    Saved { etag: Option<String>, bytes: u64 },
    /// The file the caller had was still the one the server had.
    Unchanged { etag: Option<String> },
}

/// Fetching a file into `to`, beside it first and moved in when it is whole.
#[derive(Clone)]
pub struct Fetch {
    /// The path on the machine, beginning with a slash. Ignored for a plain address.
    pub path: String,
    /// The query pairs, which the call percent-encodes.
    pub query: Vec<(String, String)>,
    /// Ask only whether the version `If-None-Match` names is still the one there.
    pub if_none_match: Option<String>,
    /// Where the whole file goes on this computer.
    pub to: PathBuf,
    /// The SHA-256 the whole file must have, when the caller knows it.
    pub sha256: Option<String>,
    /// How long without a new byte before the fetch gives up.
    pub stall: Duration,
    /// How long to wait between tries.
    pub waits: Waits,
    /// How long connecting and waiting for a byte may take.
    pub timeouts: Timeouts,
    /// A way to stop the fetch.
    pub stop: Stop,
    /// Called with bytes done and bytes in all, at most ten times a second and once at
    /// the end.
    pub progress: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>,
}

impl Fetch {
    /// A fetch into `to` that gives up after `stall` without a new byte.
    pub fn new(to: impl Into<PathBuf>, stall: Duration) -> Fetch {
        Fetch {
            path: String::new(),
            query: Vec::new(),
            if_none_match: None,
            to: to.into(),
            sha256: None,
            stall,
            waits: Waits::default(),
            timeouts: Timeouts::default(),
            stop: Stop::new(),
            progress: None,
        }
    }

    /// Sets the path on the machine.
    pub fn path(mut self, path: &str) -> Fetch {
        self.path = path.to_string();
        self
    }

    /// Adds one query pair, which the call percent-encodes.
    pub fn query(mut self, name: &str, value: &str) -> Fetch {
        self.query.push((name.to_string(), value.to_string()));
        self
    }

    /// Asks only whether `etag` is still the version there.
    pub fn if_none_match(mut self, etag: &str) -> Fetch {
        self.if_none_match = Some(etag.to_string());
        self
    }

    /// Sets the SHA-256 the whole file must have.
    pub fn sha256(mut self, hex: &str) -> Fetch {
        self.sha256 = Some(hex.to_string());
        self
    }

    /// Sets how long to wait between tries.
    pub fn waits(mut self, waits: Waits) -> Fetch {
        self.waits = waits;
        self
    }

    /// Sets how long connecting and waiting for a byte may take.
    pub fn timeouts(mut self, timeouts: Timeouts) -> Fetch {
        self.timeouts = timeouts;
        self
    }

    /// Sets the handle that stops the fetch.
    pub fn stop(mut self, stop: Stop) -> Fetch {
        self.stop = stop;
        self
    }

    /// Sets what hears how far the fetch is.
    pub fn progress(mut self, report: impl Fn(u64, u64) + Send + Sync + 'static) -> Fetch {
        self.progress = Some(Arc::new(report));
        self
    }
}
