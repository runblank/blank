//! Carrying files and small questions over HTTPS to a machine, or to the store.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde_json::Value;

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
