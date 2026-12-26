//! Carrying files and small questions over HTTPS to a machine, or to the store.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

use blank_account::allowed;
use futures_util::Stream;
use reqwest::{
    Method as HttpMethod,
    header::{
        ALLOW, AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, COOKIE, ETAG, HeaderMap,
        HeaderName, IF_NONE_MATCH, RANGE, RETRY_AFTER,
    },
};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use tokio::sync::{Mutex as AsyncMutex, oneshot};

use crate::line::{PassAnswer, Passes, Place, Reason, Waits};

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
    /// The machine is still opening, or nothing answers there right now; wait this many
    /// seconds.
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
    Saved {
        etag: Option<String>,
        bytes: u64,
        allow: Option<String>,
    },
    /// The file the caller had was still the one the server had.
    Unchanged {
        etag: Option<String>,
        allow: Option<String>,
    },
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

/// How long before a pass ends another one is asked for, in seconds.
const PLACE_MARGIN_SECS: u64 = 5 * 60;

/// One machine, as a value cheap to clone. It keeps the place and pass it was given
/// until five minutes before the pass ends, asks for another when the machine refuses it,
/// and never asks for two at the same time.
#[derive(Clone)]
pub struct Machine {
    inner: Arc<Inner>,
}

struct Inner {
    passes: AsyncMutex<Box<dyn Passes>>,
    place: Mutex<Option<Place>>,
}

impl Machine {
    /// A machine reached with the places `passes` answers.
    pub fn new(passes: impl Passes + 'static) -> Machine {
        Machine {
            inner: Arc::new(Inner {
                passes: AsyncMutex::new(Box::new(passes)),
                place: Mutex::new(None),
            }),
        }
    }

    /// The place to talk to now, asking for one when there is none or it is near its end.
    async fn place(&self) -> Result<Place, WebError> {
        if let Some(place) = self.kept_place() {
            return Ok(place);
        }
        let mut passes = self.inner.passes.lock().await;
        if let Some(place) = self.kept_place() {
            return Ok(place);
        }
        match passes.next().await {
            PassAnswer::Place(place) => {
                *lock(&self.inner.place) = Some(place.clone());
                Ok(place)
            }
            other => Err(pass_error(other)),
        }
    }

    /// Another place after the machine refused `failed`, unless another caller has
    /// already put a new one in.
    async fn fresh_after(&self, failed: &str) -> Result<Place, WebError> {
        if let Some(place) = lock(&self.inner.place).as_ref()
            && place.pass != failed
        {
            return Ok(place.clone());
        }
        let mut passes = self.inner.passes.lock().await;
        if let Some(place) = lock(&self.inner.place).as_ref()
            && place.pass != failed
        {
            return Ok(place.clone());
        }
        match passes.next().await {
            PassAnswer::Place(place) => {
                *lock(&self.inner.place) = Some(place.clone());
                Ok(place)
            }
            other => Err(pass_error(other)),
        }
    }

    /// The kept place while it has more than five minutes left.
    fn kept_place(&self) -> Option<Place> {
        let held = lock(&self.inner.place);
        let place = held.as_ref()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        if place.ends > now && place.ends - now >= PLACE_MARGIN_SECS {
            Some(place.clone())
        } else {
            None
        }
    }
}

/// Locks a mutex even when a panic left it poisoned.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// What a pass answer that is not a place means.
fn pass_error(answer: PassAnswer) -> WebError {
    match answer {
        PassAnswer::Unreachable => WebError::NoConnection,
        PassAnswer::Starting { seconds } => WebError::Starting {
            retry_after: seconds,
        },
        PassAnswer::Stop(reason) => WebError::Over(reason),
        PassAnswer::Place(_) => WebError::Other,
    }
}

impl Method {
    fn reqwest(self) -> HttpMethod {
        match self {
            Method::Get => HttpMethod::GET,
            Method::Post => HttpMethod::POST,
            Method::Put => HttpMethod::PUT,
            Method::Delete => HttpMethod::DELETE,
            Method::Head => HttpMethod::HEAD,
        }
    }
}

/// The HTTP client for small questions and fetches.
fn async_client(timeouts: Timeouts) -> Result<reqwest::Client, WebError> {
    reqwest::Client::builder()
        .connect_timeout(timeouts.connect)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| WebError::Other)
}

/// The address of `path` on `base`, with `query` pairs percent-encoded.
fn join_url(base: &str, path: &str, query: &[(String, String)]) -> Result<reqwest::Url, WebError> {
    let mut url = reqwest::Url::parse(base).map_err(|_| WebError::NoConnection)?;
    if !allowed(url.as_str()) {
        return Err(WebError::NoConnection);
    }
    url.set_path(path);
    url.set_query(None);
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (name, value) in query {
            pairs.append_pair(name, value);
        }
    }
    Ok(url)
}

/// Whether a header asks for something only the caller may set.
fn reserved_header(name: &str) -> bool {
    ["origin", "authorization", "cookie", "host"]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
}

/// Adds a caller's headers and, for a machine, its pass and cookie, and never an Origin.
fn add_headers(
    mut builder: reqwest::RequestBuilder,
    headers: &[(String, String)],
    place: Option<&Place>,
) -> reqwest::RequestBuilder {
    for (name, value) in headers {
        if !reserved_header(name) {
            builder = builder.header(name, value);
        }
    }
    if let Some(place) = place {
        builder = builder.header(AUTHORIZATION, format!("Bearer {}", place.pass));
        if let Some(cookie) = &place.cookie {
            builder = builder.header(COOKIE, cookie);
        }
    }
    builder
}

/// One header as text, when present and readable.
fn header_text(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// A whole number in one header, when present and whole.
fn header_u64(headers: &HeaderMap, name: HeaderName) -> Option<u64> {
    header_text(headers, name).and_then(|text| text.trim().parse::<u64>().ok())
}

/// The code an error answer names, when it names one.
fn code_of(json: Option<&Value>) -> String {
    json.and_then(|value| value.get("error"))
        .and_then(|code| code.as_str())
        .map(str::to_string)
        .unwrap_or_default()
}

/// Sets the stop on drop unless disarmed, so a dropped future also stops its work.
struct StopGuard {
    stop: Stop,
    armed: bool,
}

impl StopGuard {
    fn new(stop: Stop) -> StopGuard {
        StopGuard { stop, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StopGuard {
    fn drop(&mut self) {
        if self.armed {
            self.stop.stop();
        }
    }
}

/// The runtime one call runs on, on a thread of its own.
fn runtime() -> Result<tokio::runtime::Runtime, WebError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| WebError::Other)
}

/// Runs `work` on a thread of its own and waits for what it returns.
async fn in_thread<T: Send + 'static>(
    name: &'static str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (said, heard) = oneshot::channel();
    let thread = std::thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            let _ = said.send(work());
        })
        .ok()?;
    let result = heard.await.ok()?;
    let _ = thread.join();
    Some(result)
}

/// Waits until `stop` is asked, looking every 25 milliseconds.
async fn wait_stopped(stop: &Stop) {
    if stop.is_stopped() {
        return;
    }
    loop {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if stop.is_stopped() {
            return;
        }
    }
}

/// What waiting for one step of work ended with.
enum Step<T> {
    Done(T),
    TimedOut,
    Stopped,
}

/// Waits for `future`, at most `limit`, unless `stop` is asked first.
async fn wait_future<F: std::future::Future>(
    stop: &Stop,
    limit: Duration,
    future: F,
) -> Step<F::Output> {
    tokio::select! {
        _ = wait_stopped(stop) => Step::Stopped,
        result = tokio::time::timeout(limit, future) => match result {
            Ok(value) => Step::Done(value),
            Err(_) => Step::TimedOut,
        },
    }
}

/// The most a small question reads from an answer, in bytes (1 MiB).
const MAX_ANSWER: usize = 1024 * 1024;

/// Reads a small JSON answer, turning a refusal or a too-long wait into its error.
async fn read_answer(
    mut response: reqwest::Response,
    stop: &Stop,
    silent: Duration,
) -> Result<Answer, WebError> {
    let status = response.status().as_u16();
    let retry_after = header_u64(response.headers(), RETRY_AFTER);
    let etag = header_text(response.headers(), ETAG);
    let allow = header_text(response.headers(), ALLOW);
    // The host in front of a machine says 502 or 504 itself while its server starts anew.
    if matches!(status, 502..=504) {
        return Err(WebError::Starting {
            retry_after: retry_after.unwrap_or(1),
        });
    }
    let ok = (200..300).contains(&status) || status == 304;
    let mut body = Vec::new();
    loop {
        match wait_future(stop, silent, response.chunk()).await {
            Step::Done(Ok(Some(chunk))) => {
                if body.len().saturating_add(chunk.len()) > MAX_ANSWER {
                    if ok {
                        return Err(WebError::TooBig);
                    }
                    break;
                }
                body.extend_from_slice(&chunk);
            }
            Step::Done(Ok(None)) => break,
            Step::Done(Err(_)) | Step::TimedOut => {
                if ok {
                    return Err(WebError::NoConnection);
                }
                break;
            }
            Step::Stopped => return Err(WebError::Stopped),
        }
    }
    let json = if body.is_empty() {
        None
    } else {
        match serde_json::from_slice::<Value>(&body) {
            Ok(value) => Some(value),
            Err(_) if ok => return Err(WebError::Other),
            Err(_) => None,
        }
    };
    if ok {
        Ok(Answer {
            status,
            etag,
            allow,
            json,
        })
    } else {
        Err(WebError::Refused {
            status,
            code: code_of(json.as_ref()),
        })
    }
}

impl Machine {
    /// Asks the machine a small question.
    pub async fn ask(&self, request: Ask) -> Result<Answer, WebError> {
        let stop = request.stop.clone();
        let mut guard = StopGuard::new(stop);
        let machine = self.clone();
        let result = in_thread("blank-web", move || machine.ask_here(request)).await;
        guard.disarm();
        result.unwrap_or(Err(WebError::Other))
    }

    fn ask_here(&self, request: Ask) -> Result<Answer, WebError> {
        let runtime = runtime()?;
        runtime.block_on(self.ask_async(request))
    }
}

impl Machine {
    async fn ask_async(&self, request: Ask) -> Result<Answer, WebError> {
        let client = async_client(request.timeouts)?;
        let stop = request.stop.clone();
        let mut fresh = false;
        let mut failed = String::new();
        loop {
            if stop.is_stopped() {
                return Err(WebError::Stopped);
            }
            let place = if fresh {
                tokio::select! {
                    _ = wait_stopped(&stop) => return Err(WebError::Stopped),
                    place = self.fresh_after(&failed) => place?,
                }
            } else {
                tokio::select! {
                    _ = wait_stopped(&stop) => return Err(WebError::Stopped),
                    place = self.place() => place?,
                }
            };
            let url = join_url(&place.address, &request.path, &request.query)?;
            let mut builder = client.request(request.method.reqwest(), url);
            builder = add_headers(builder, &request.headers, Some(&place));
            if let Some(body) = &request.body {
                let bytes = serde_json::to_vec(body).map_err(|_| WebError::Other)?;
                builder = builder.header(CONTENT_TYPE, "application/json").body(bytes);
            }
            let response = match wait_future(&stop, request.timeouts.silent, builder.send()).await {
                Step::Done(Ok(response)) => response,
                Step::Done(Err(_)) | Step::TimedOut => return Err(WebError::NoConnection),
                Step::Stopped => return Err(WebError::Stopped),
            };
            if response.status().as_u16() == 401 && !fresh {
                fresh = true;
                failed = place.pass;
                continue;
            }
            return read_answer(response, &stop, request.timeouts.silent).await;
        }
    }
}

/// The least time between two progress reports.
const PROGRESS_STEP: Duration = Duration::from_millis(100);

/// A temporary file beside its place, removed on drop unless it was moved in.
struct TempFile {
    path: PathBuf,
    armed: bool,
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// What hears how far a file is, at most ten times a second and once at the end.
struct Reporter {
    report: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>,
    last: Option<Instant>,
    last_done: u64,
    last_total: u64,
    latest_done: u64,
    latest_total: u64,
    finished: bool,
}

impl Reporter {
    fn new(report: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>) -> Reporter {
        Reporter {
            report,
            last: None,
            last_done: 0,
            last_total: 0,
            latest_done: 0,
            latest_total: 0,
            finished: false,
        }
    }

    fn with_total(report: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>, total: u64) -> Reporter {
        let mut reporter = Reporter::new(report);
        reporter.latest_total = total;
        reporter
    }

    fn step(&mut self, done: u64, total: u64) {
        self.latest_done = done;
        self.latest_total = total;
        let Some(report) = &self.report else {
            return;
        };
        let due = self.last.is_none_or(|last| last.elapsed() >= PROGRESS_STEP);
        let changed = self.last.is_none() || done != self.last_done || total != self.last_total;
        if due && changed {
            report(done, total);
            self.last = Some(Instant::now());
            self.last_done = done;
            self.last_total = total;
        }
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(report) = &self.report {
            let already = self.last.is_some()
                && self.last_done == self.latest_done
                && self.last_total == self.latest_total;
            if !already {
                report(self.latest_done, self.latest_total);
            }
        }
    }
}

/// Maps a local disk error to the error the app has words for.
fn map_io(error: io::Error) -> WebError {
    if error.kind() == io::ErrorKind::StorageFull
        || matches!(error.raw_os_error(), Some(28) | Some(69))
    {
        WebError::Full
    } else {
        WebError::WriteFailed
    }
}

/// A whole number of bytes as lowercase hex.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Whether two answers describe the same whole file.
fn same_file(
    old_etag: Option<&str>,
    new_etag: Option<&str>,
    old_total: Option<u64>,
    new_total: u64,
) -> bool {
    if let (Some(old), Some(new)) = (old_etag, new_etag)
        && old != new
    {
        return false;
    }
    if let Some(old) = old_total
        && old != new_total
    {
        return false;
    }
    true
}

/// The content length a response names.
fn content_length(headers: &HeaderMap) -> Option<u64> {
    header_u64(headers, CONTENT_LENGTH)
}

/// The start, last byte and whole length in `Content-Range`.
fn content_range(headers: &HeaderMap) -> Option<(u64, u64, Option<u64>)> {
    let text = header_text(headers, CONTENT_RANGE)?;
    let rest = text.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    let total = if total.trim() == "*" {
        None
    } else {
        Some(total.trim().parse().ok()?)
    };
    Some((start, end, total))
}

/// How long to wait after `failed` tries in a row, as a line waits.
fn backoff_wait(waits: &Waits, failed: usize) -> Duration {
    use rand::RngExt as _;
    let base = waits.backoff[failed.min(waits.backoff.len() - 1)];
    let roll = rand::rng().random::<f64>();
    let factor = (1.0 - waits.spread + roll * 2.0 * waits.spread).max(0.0);
    base.mul_f64(factor)
}

/// Keeps temporary file names apart within one process.
static TEMP_SERIAL: AtomicU64 = AtomicU64::new(0);

/// A fetch into a temporary file beside its place.
struct Download {
    pub to: PathBuf,
    pub if_none_match: Option<String>,
    sha256: Option<String>,
    pub stall: Duration,
    pub waits: Waits,
    pub timeouts: Timeouts,
    pub stop: Stop,
    temp: Option<TempFile>,
    file: Option<File>,
    offset: u64,
    best: u64,
    total: Option<u64>,
    pub etag: Option<String>,
    allow: Option<String>,
    hash: Option<Sha256>,
    last_gain: Instant,
    failed: usize,
    received: bool,
    reporter: Reporter,
}

impl Download {
    fn new(request: &Fetch) -> Download {
        Download {
            to: request.to.clone(),
            if_none_match: request.if_none_match.clone(),
            sha256: request.sha256.clone(),
            stall: request.stall,
            waits: request.waits.clone(),
            timeouts: request.timeouts,
            stop: request.stop.clone(),
            temp: None,
            file: None,
            offset: 0,
            best: 0,
            total: None,
            etag: None,
            allow: None,
            hash: request.sha256.as_ref().map(|_| Sha256::new()),
            last_gain: Instant::now(),
            failed: 0,
            received: false,
            reporter: Reporter::new(request.progress.clone()),
        }
    }

    fn open_temp(&mut self) -> Result<(), WebError> {
        if self.temp.is_some() {
            return Ok(());
        }
        let folder = self
            .to
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        fs::create_dir_all(&folder).map_err(map_io)?;
        for _ in 0..16 {
            let serial = TEMP_SERIAL.fetch_add(1, Ordering::Relaxed);
            let path = folder.join(format!(".{}.{}.blankpart", std::process::id(), serial));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            match options.open(&path) {
                Ok(file) => {
                    self.temp = Some(TempFile { path, armed: true });
                    self.file = Some(file);
                    return Ok(());
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(map_io(error)),
            }
        }
        Err(WebError::WriteFailed)
    }

    /// Starts again from the first byte, keeping what says which file it is unless it is
    /// another file.
    fn restart(&mut self, new_file: bool) -> Result<(), WebError> {
        if let Some(file) = &mut self.file {
            file.set_len(0).map_err(map_io)?;
            file.seek(SeekFrom::Start(0)).map_err(map_io)?;
        }
        self.offset = 0;
        self.hash = self.sha256.as_ref().map(|_| Sha256::new());
        if new_file {
            self.etag = None;
            self.total = None;
            self.best = 0;
            self.last_gain = Instant::now();
        }
        Ok(())
    }

    fn write_chunk(&mut self, chunk: &[u8]) -> Result<(), WebError> {
        let file = self.file.as_mut().ok_or(WebError::WriteFailed)?;
        file.write_all(chunk).map_err(map_io)?;
        self.offset += chunk.len() as u64;
        if !chunk.is_empty() {
            self.received = true;
        }
        if let Some(hash) = &mut self.hash {
            hash.update(chunk);
        }
        Ok(())
    }
}

/// What one try's answer lets the download do.
enum Prepare {
    Unchanged { etag: Option<String> },
    Whole { total: u64 },
    Part { bytes: u64 },
    Again,
}

impl Download {
    fn prepare(&mut self, status: u16, headers: &HeaderMap) -> Result<Prepare, WebError> {
        self.allow = header_text(headers, ALLOW);
        let new_etag = header_text(headers, ETAG);
        match status {
            304 => {
                if self.offset == 0 && self.if_none_match.is_some() {
                    let etag = new_etag.or_else(|| self.if_none_match.clone());
                    Ok(Prepare::Unchanged { etag })
                } else {
                    Err(WebError::Refused {
                        status: 304,
                        code: String::new(),
                    })
                }
            }
            200 => {
                let total = content_length(headers).ok_or(WebError::WrongFile)?;
                if self.offset > 0 {
                    let same =
                        same_file(self.etag.as_deref(), new_etag.as_deref(), self.total, total);
                    self.restart(!same)?;
                    if !same {
                        self.last_gain = Instant::now();
                    }
                }
                self.etag = new_etag.or_else(|| self.etag.take());
                self.total = Some(total);
                self.if_none_match = None;
                self.open_temp()?;
                self.reporter.step(self.offset, total);
                Ok(Prepare::Whole { total })
            }
            206 => {
                let (start, end, total_part) = content_range(headers).ok_or(WebError::WrongFile)?;
                let total = total_part.or(self.total).ok_or(WebError::WrongFile)?;
                if end < start || end >= total {
                    return Err(WebError::WrongFile);
                }
                if start != self.offset {
                    self.restart(true)?;
                    return Ok(Prepare::Again);
                }
                if self.offset > 0 {
                    let same =
                        same_file(self.etag.as_deref(), new_etag.as_deref(), self.total, total);
                    if !same {
                        self.restart(true)?;
                        self.etag = new_etag;
                        self.total = Some(total);
                        return Ok(Prepare::Again);
                    }
                }
                let bytes = end - start + 1;
                if let Some(length) = content_length(headers)
                    && length != bytes
                {
                    return Err(WebError::WrongFile);
                }
                self.etag = new_etag.or_else(|| self.etag.take());
                self.total = Some(total);
                self.if_none_match = None;
                self.open_temp()?;
                self.reporter.step(self.offset, total);
                Ok(Prepare::Part { bytes })
            }
            416 if self.offset > 0 => {
                self.restart(true)?;
                Ok(Prepare::Again)
            }
            _ => Err(WebError::Refused {
                status,
                code: String::new(),
            }),
        }
    }
}

/// How one reading of a body ended.
enum Try {
    Done,
    Continue,
    Break,
}

impl Download {
    async fn take_body(
        &mut self,
        mut response: reqwest::Response,
        bytes: u64,
    ) -> Result<Try, WebError> {
        let total = self.total.unwrap_or(bytes);
        let mut got = 0u64;
        loop {
            if self.stop.is_stopped() {
                return Err(WebError::Stopped);
            }
            if got == bytes {
                break;
            }
            match wait_future(&self.stop, self.timeouts.silent, response.chunk()).await {
                Step::Done(Ok(Some(chunk))) => {
                    let remaining = bytes - got;
                    if chunk.len() as u64 > remaining {
                        return Err(WebError::WrongFile);
                    }
                    self.write_chunk(&chunk)?;
                    got += chunk.len() as u64;
                    if self.offset > self.best {
                        self.best = self.offset;
                        self.last_gain = Instant::now();
                    }
                    self.reporter.step(self.offset, total);
                }
                Step::Done(Ok(None)) => return Ok(Try::Break),
                Step::Done(Err(_)) | Step::TimedOut => return Ok(Try::Break),
                Step::Stopped => return Err(WebError::Stopped),
            }
        }
        if got != bytes {
            return Ok(Try::Break);
        }
        if let Some(total) = self.total
            && self.offset >= total
        {
            if self.offset != total {
                return Err(WebError::WrongFile);
            }
            self.finish()?;
            return Ok(Try::Done);
        }
        Ok(Try::Continue)
    }

    fn finish(&mut self) -> Result<(), WebError> {
        if let Some(mut file) = self.file.take() {
            file.flush().map_err(map_io)?;
        }
        if let Some(expected) = &self.sha256 {
            let digest = self
                .hash
                .take()
                .map(|hash| hex(&hash.finalize()))
                .unwrap_or_default();
            if !digest.eq_ignore_ascii_case(expected.trim()) {
                return Err(WebError::WrongFile);
            }
        }
        let temp = self.temp.as_mut().ok_or(WebError::WriteFailed)?;
        let moved = match fs::rename(&temp.path, &self.to) {
            Ok(()) => Ok(()),
            Err(first) => {
                if self.to.exists() {
                    let _ = fs::remove_file(&self.to);
                    fs::rename(&temp.path, &self.to).map_err(|_| first)
                } else {
                    Err(first)
                }
            }
        };
        moved.map_err(map_io)?;
        temp.armed = false;
        self.reporter.finish();
        Ok(())
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        if self.temp.is_some() {
            self.reporter.finish();
        }
    }
}

/// Waits after a break, unless the fetch is stopped or has gone too long without a new
/// byte.
async fn after_break(download: &mut Download, stop: &Stop, before: u64) -> Result<(), WebError> {
    if download.best > before {
        download.failed = 0;
    }
    let wait = backoff_wait(&download.waits, download.failed);
    download.failed = download.failed.saturating_add(1);
    let left = download.stall.saturating_sub(download.last_gain.elapsed());
    if left.is_zero() {
        return Err(WebError::NoConnection);
    }
    tokio::select! {
        _ = wait_stopped(stop) => Err(WebError::Stopped),
        _ = tokio::time::sleep(wait.min(left)) => Ok(()),
    }
}

/// Waits as many seconds as a machine that is opening says, capped by the stall.
async fn wait_starting(
    download: &mut Download,
    stop: &Stop,
    retry_after: u64,
) -> Result<(), WebError> {
    let left = download.stall.saturating_sub(download.last_gain.elapsed());
    if left.is_zero() {
        return Err(WebError::NoConnection);
    }
    let wait = Duration::from_secs(retry_after);
    let wait = if wait.is_zero() {
        Duration::from_millis(100)
    } else {
        wait
    };
    tokio::select! {
        _ = wait_stopped(stop) => Err(WebError::Stopped),
        _ = tokio::time::sleep(wait.min(left)) => Ok(()),
    }
}

/// Makes a fetch wait and try again for a reason that heals, once a byte has come.
async fn recover_fetch(
    download: &mut Download,
    stop: &Stop,
    before: u64,
    error: WebError,
) -> Result<(), WebError> {
    match error {
        WebError::Stopped => Err(WebError::Stopped),
        WebError::Over(reason) => Err(WebError::Over(reason)),
        WebError::Starting { retry_after } if download.received => {
            wait_starting(download, stop, retry_after).await
        }
        WebError::NoConnection if download.received => after_break(download, stop, before).await,
        other => Err(other),
    }
}

impl Machine {
    /// Fetches a file from the machine into `request.to`.
    pub async fn fetch(&self, request: Fetch) -> Result<Fetched, WebError> {
        let stop = request.stop.clone();
        let mut guard = StopGuard::new(stop);
        let machine = self.clone();
        let result = in_thread("blank-web", move || machine.fetch_here(request)).await;
        guard.disarm();
        result.unwrap_or(Err(WebError::Other))
    }

    fn fetch_here(&self, request: Fetch) -> Result<Fetched, WebError> {
        let runtime = runtime()?;
        runtime.block_on(self.fetch_async(request))
    }
}

impl Machine {
    async fn fetch_async(&self, request: Fetch) -> Result<Fetched, WebError> {
        let client = async_client(request.timeouts)?;
        let stop = request.stop.clone();
        let mut download = Download::new(&request);
        'tries: loop {
            if stop.is_stopped() {
                return Err(WebError::Stopped);
            }
            if download.last_gain.elapsed() >= download.stall {
                return Err(WebError::NoConnection);
            }
            let before = download.best;
            let place = tokio::select! {
                _ = wait_stopped(&stop) => return Err(WebError::Stopped),
                place = self.place() => place,
            };
            let mut place = match place {
                Ok(place) => place,
                Err(error) => {
                    recover_fetch(&mut download, &stop, before, error).await?;
                    continue 'tries;
                }
            };
            let mut fresh = false;
            let mut failed = String::new();
            let response = loop {
                if fresh {
                    let answer = tokio::select! {
                        _ = wait_stopped(&stop) => return Err(WebError::Stopped),
                        place = self.fresh_after(&failed) => place,
                    };
                    place = match answer {
                        Ok(place) => place,
                        Err(error) => {
                            recover_fetch(&mut download, &stop, before, error).await?;
                            continue 'tries;
                        }
                    };
                }
                let url = join_url(&place.address, &request.path, &request.query)?;
                let mut builder = client.get(url);
                builder = add_headers(builder, &[], Some(&place));
                if download.offset > 0 {
                    builder = builder.header(RANGE, format!("bytes={}-", download.offset));
                } else if let Some(tag) = &download.if_none_match {
                    builder = builder.header(IF_NONE_MATCH, tag);
                }
                let sent = wait_future(&stop, request.timeouts.silent, builder.send()).await;
                let response = match sent {
                    Step::Done(Ok(response)) => response,
                    Step::Done(Err(_)) | Step::TimedOut => {
                        after_break(&mut download, &stop, before).await?;
                        continue 'tries;
                    }
                    Step::Stopped => return Err(WebError::Stopped),
                };
                if response.status().as_u16() == 401 && !fresh {
                    fresh = true;
                    failed = place.pass.clone();
                    continue;
                }
                break response;
            };
            let status = response.status().as_u16();
            let usable = matches!(status, 200 | 206)
                || (status == 304 && download.offset == 0)
                || (status == 416 && download.offset > 0);
            if !usable {
                match read_answer(response, &stop, request.timeouts.silent).await {
                    Ok(_) => {
                        return Err(WebError::Refused {
                            status,
                            code: String::new(),
                        });
                    }
                    Err(error) => {
                        recover_fetch(&mut download, &stop, before, error).await?;
                        continue 'tries;
                    }
                }
            }
            let plan = download.prepare(status, response.headers())?;
            let outcome = match plan {
                Prepare::Unchanged { etag } => {
                    return Ok(Fetched::Unchanged {
                        etag,
                        allow: download.allow.clone(),
                    });
                }
                Prepare::Again => continue 'tries,
                Prepare::Whole { total } => download.take_body(response, total).await?,
                Prepare::Part { bytes } => download.take_body(response, bytes).await?,
            };
            match outcome {
                Try::Done => {
                    return Ok(Fetched::Saved {
                        etag: download.etag.clone(),
                        bytes: download.total.unwrap_or(download.offset),
                        allow: download.allow.clone(),
                    });
                }
                Try::Continue => continue 'tries,
                Try::Break => {
                    after_break(&mut download, &stop, before).await?;
                    continue 'tries;
                }
            }
        }
    }
}

/// Asks a plain address with no pass and no cookie, for the store. It resumes after a
/// break and checks the SHA-256 when the caller knows it.
pub async fn fetch_plain(address: &str, request: Fetch) -> Result<Fetched, WebError> {
    let stop = request.stop.clone();
    let mut guard = StopGuard::new(stop);
    let address = address.to_string();
    let result = in_thread("blank-web", move || {
        let runtime = runtime()?;
        let url = reqwest::Url::parse(&address).map_err(|_| WebError::NoConnection)?;
        if !allowed(url.as_str()) {
            return Err(WebError::NoConnection);
        }
        runtime.block_on(fetch_plain_async(url, request))
    })
    .await;
    guard.disarm();
    result.unwrap_or(Err(WebError::Other))
}

/// Fetches a plain address with no pass and no cookie, resuming after a break.
async fn fetch_plain_async(url: reqwest::Url, request: Fetch) -> Result<Fetched, WebError> {
    let client = async_client(request.timeouts)?;
    let stop = request.stop.clone();
    let mut download = Download::new(&request);
    'tries: loop {
        if stop.is_stopped() {
            return Err(WebError::Stopped);
        }
        if download.last_gain.elapsed() >= download.stall {
            return Err(WebError::NoConnection);
        }
        let before = download.best;
        let mut builder = client.get(url.clone());
        if download.offset > 0 {
            builder = builder.header(RANGE, format!("bytes={}-", download.offset));
        } else if let Some(tag) = &download.if_none_match {
            builder = builder.header(IF_NONE_MATCH, tag);
        }
        let response = match wait_future(&stop, request.timeouts.silent, builder.send()).await {
            Step::Done(Ok(response)) => response,
            Step::Done(Err(_)) | Step::TimedOut => {
                after_break(&mut download, &stop, before).await?;
                continue 'tries;
            }
            Step::Stopped => return Err(WebError::Stopped),
        };
        let status = response.status().as_u16();
        let usable = matches!(status, 200 | 206)
            || (status == 304 && download.offset == 0)
            || (status == 416 && download.offset > 0);
        if !usable {
            match read_answer(response, &stop, request.timeouts.silent).await {
                Ok(_) => {
                    return Err(WebError::Refused {
                        status,
                        code: String::new(),
                    });
                }
                Err(error) => {
                    recover_fetch(&mut download, &stop, before, error).await?;
                    continue 'tries;
                }
            }
        }
        let plan = download.prepare(status, response.headers())?;
        let outcome = match plan {
            Prepare::Unchanged { etag } => {
                return Ok(Fetched::Unchanged {
                    etag,
                    allow: download.allow.clone(),
                });
            }
            Prepare::Again => continue 'tries,
            Prepare::Whole { total } => download.take_body(response, total).await?,
            Prepare::Part { bytes } => download.take_body(response, bytes).await?,
        };
        match outcome {
            Try::Done => {
                return Ok(Fetched::Saved {
                    etag: download.etag.clone(),
                    bytes: download.total.unwrap_or(download.offset),
                    allow: download.allow.clone(),
                });
            }
            Try::Continue => continue 'tries,
            Try::Break => {
                after_break(&mut download, &stop, before).await?;
                continue 'tries;
            }
        }
    }
}

/// When the last piece of a send was taken and whether all of them were.
struct SendTaken {
    last: Instant,
    finished: bool,
}

/// The pieces of a file, or a stretch of one, read only as the client takes them.
struct SendStream {
    file: File,
    remaining: u64,
    done: u64,
    total: u64,
    stop: Stop,
    reporter: Arc<Mutex<Reporter>>,
    taken: Arc<Mutex<SendTaken>>,
    local: Arc<Mutex<Option<WebError>>>,
}

impl Stream for SendStream {
    type Item = io::Result<Vec<u8>>;

    fn poll_next(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.stop.is_stopped() {
            return Poll::Ready(Some(Err(io::Error::other("stopped"))));
        }
        if this.remaining == 0 {
            return Poll::Ready(None);
        }
        let want = this.remaining.min(64 * 1024) as usize;
        let mut piece = vec![0u8; want];
        match this.file.read(&mut piece) {
            Ok(0) => {
                *lock(&this.local) = Some(WebError::WriteFailed);
                Poll::Ready(Some(Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the file ended early",
                ))))
            }
            Ok(count) => {
                piece.truncate(count);
                this.remaining -= count as u64;
                this.done += count as u64;
                {
                    let mut taken = lock(&this.taken);
                    taken.last = Instant::now();
                    if this.remaining == 0 {
                        taken.finished = true;
                    }
                }
                lock(&this.reporter).step(this.done, this.total);
                Poll::Ready(Some(Ok(piece)))
            }
            Err(error) => {
                *lock(&this.local) = Some(map_io(error));
                Poll::Ready(Some(Err(io::Error::other("the file could not be read"))))
            }
        }
    }
}

/// Waits for a send's answer while watching its pieces and the stop.
async fn send_watching(
    stop: &Stop,
    local: &Mutex<Option<WebError>>,
    taken: &Mutex<SendTaken>,
    timeouts: Timeouts,
    future: impl std::future::Future<Output = Result<reqwest::Response, reqwest::Error>>,
) -> Result<reqwest::Response, WebError> {
    tokio::pin!(future);
    loop {
        tokio::select! {
            _ = wait_stopped(stop) => return Err(WebError::Stopped),
            result = &mut future => {
                return match result {
                    Ok(response) => Ok(response),
                    Err(_) => {
                        if stop.is_stopped() {
                            Err(WebError::Stopped)
                        } else if let Some(error) = lock(local).take() {
                            Err(error)
                        } else {
                            Err(WebError::NoConnection)
                        }
                    }
                };
            }
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
        if stop.is_stopped() {
            return Err(WebError::Stopped);
        }
        if let Some(error) = lock(local).take() {
            return Err(error);
        }
        let (finished, last) = {
            let taken = lock(taken);
            (taken.finished, taken.last)
        };
        let limit = if finished {
            timeouts.silent.saturating_mul(2)
        } else {
            timeouts.silent
        };
        if last.elapsed() >= limit {
            return Err(WebError::NoConnection);
        }
    }
}

impl Machine {
    /// Sends a file, or a stretch of one, to the machine. It does not try again by itself
    /// when the line breaks; the caller decides.
    pub async fn send(&self, request: SendFile) -> Result<Answer, WebError> {
        let stop = request.stop.clone();
        let mut guard = StopGuard::new(stop);
        let machine = self.clone();
        let result = in_thread("blank-web", move || machine.send_here(request)).await;
        guard.disarm();
        result.unwrap_or(Err(WebError::Other))
    }
}

impl Machine {
    fn send_here(&self, request: SendFile) -> Result<Answer, WebError> {
        let runtime = runtime()?;
        let reporter = Arc::new(Mutex::new(Reporter::with_total(
            request.progress.clone(),
            request.length,
        )));
        let result = runtime.block_on(self.send_async(&request, reporter.clone()));
        lock(&reporter).finish();
        result
    }

    async fn send_async(
        &self,
        request: &SendFile,
        reporter: Arc<Mutex<Reporter>>,
    ) -> Result<Answer, WebError> {
        let client = async_client(request.timeouts)?;
        let stop = request.stop.clone();
        let mut fresh = false;
        let mut failed = String::new();
        loop {
            if stop.is_stopped() {
                return Err(WebError::Stopped);
            }
            let place = if fresh {
                tokio::select! {
                    _ = wait_stopped(&stop) => return Err(WebError::Stopped),
                    place = self.fresh_after(&failed) => place?,
                }
            } else {
                tokio::select! {
                    _ = wait_stopped(&stop) => return Err(WebError::Stopped),
                    place = self.place() => place?,
                }
            };
            let url = join_url(&place.address, &request.path, &request.query)?;
            let mut file = File::open(&request.file).map_err(map_io)?;
            let size = file.metadata().map_err(map_io)?.len();
            let end = request
                .from
                .checked_add(request.length)
                .ok_or(WebError::WriteFailed)?;
            if end > size {
                return Err(WebError::WriteFailed);
            }
            file.seek(SeekFrom::Start(request.from)).map_err(map_io)?;
            let local = Arc::new(Mutex::new(None));
            let taken = Arc::new(Mutex::new(SendTaken {
                last: Instant::now(),
                finished: request.length == 0,
            }));
            let stream = SendStream {
                file,
                remaining: request.length,
                done: 0,
                total: request.length,
                stop: stop.clone(),
                reporter: reporter.clone(),
                taken: taken.clone(),
                local: local.clone(),
            };
            let body = reqwest::Body::wrap_stream(stream);
            let mut builder = client
                .request(request.method.reqwest(), url)
                .body(body)
                .header(CONTENT_LENGTH, request.length.to_string());
            builder = add_headers(builder, &request.headers, Some(&place));
            let response =
                send_watching(&stop, &local, &taken, request.timeouts, builder.send()).await?;
            if response.status().as_u16() == 401 && !fresh {
                failed = place.pass;
                fresh = true;
                continue;
            }
            let answer_wait = {
                let taken = lock(&taken);
                if taken.finished {
                    Some(
                        request
                            .timeouts
                            .silent
                            .saturating_mul(2)
                            .saturating_sub(taken.last.elapsed()),
                    )
                } else {
                    None
                }
            };
            let wait = match answer_wait {
                Some(left) if left.is_zero() => Duration::from_millis(1),
                Some(left) => left,
                None => request.timeouts.silent,
            };
            return read_answer(response, &stop, wait).await;
        }
    }
}
