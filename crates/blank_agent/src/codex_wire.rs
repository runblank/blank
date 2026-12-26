//! The line to Codex: running `codex app-server` and speaking its dialect of JSON-RPC over
//! standard input and output, one JSON object per line and without a `jsonrpc` field.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};

use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};

/// The name Blank gives Codex in its environment, so Codex's own logs and its model catalog
/// know which program is driving it.
const ORIGINATOR: &str = "Blank";

/// The version Blank tells Codex it is.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long Codex gets to stop by itself after its input is closed, before it is killed.
const END_WAIT: Duration = Duration::from_secs(2);

/// How often the thread that watches Codex checks whether it has ended.
const WATCH_WAIT: Duration = Duration::from_millis(200);

/// The most characters of one line of Codex's error output kept in Blank's log.
const LOG_MOST: usize = 200;

/// Whoever listens to what Codex says on its own and asks of Blank. Its methods are called
/// one at a time, in the order Codex sent them, on a thread of the line's own, so they
/// must not block for long and must not ask the line anything.
pub(crate) trait Listener: Send + 'static {
    /// A notification from Codex. There is no answer to send back.
    fn notified(&mut self, method: &str, params: Value);
    /// A request from Codex, such as an approval. The value returned is sent back as its
    /// result; `None` answers that the method is not known.
    fn asked(&mut self, method: &str, params: Value) -> Option<Value>;
}

/// Something Codex sends that the listener handles on its own thread.
enum Incoming {
    /// A notification from Codex.
    Notified { method: String, params: Value },
    /// A request from Codex, with the id its answer goes back by.
    Asked {
        id: Value,
        method: String,
        params: Value,
    },
}

/// Why a request on the line to Codex did not give an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WireError {
    /// Codex answered with this error object, as its `error` field held it.
    Refused(Value),
    /// Codex gave no answer within the time allowed.
    TookTooLong,
    /// Codex has gone away, or the line to it is closed.
    Gone,
}

/// A running `codex app-server` and the pipes that talk to it. Dropping it stops Codex,
/// politely at first and then firmly.
pub(crate) struct CodexWire {
    /// What the threads of the line share.
    inner: Arc<Inner>,
    /// The running program and its group, shared so they can be ended while the watcher
    /// watches it.
    running: Arc<Mutex<crate::programs::Running>>,
    /// Told once when Codex has ended and been collected.
    exited: Mutex<Option<mpsc::Receiver<()>>>,
    /// The threads that write to Codex, read from it and wait for it.
    threads: Vec<JoinHandle<()>>,
}

impl CodexWire {
    /// Starts `codex app-server` from `program`, in `folder` when given, and keeps its
    /// output off the screen. Codex's error output is logged, shortened. Blocks only while
    /// the program starts.
    pub(crate) fn start(
        program: &Path,
        folder: Option<&Path>,
        listener: Box<dyn Listener>,
    ) -> std::io::Result<CodexWire> {
        let mut command = Command::new(program);
        command.args(["app-server", "-c", "thread_unload_delay_secs=0"]);
        if let Some(folder) = folder {
            command.current_dir(folder);
        }
        command.env("CODEX_INTERNAL_ORIGINATOR_OVERRIDE", ORIGINATOR);
        crate::setup::add_program_folder(&mut command, program);
        crate::setup::hide_console(&mut command);
        let mut running = crate::programs::start(
            command,
            crate::programs::Pipes {
                stdin: Stdio::piped(),
                stdout: Stdio::piped(),
                stderr: Stdio::piped(),
            },
        )?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (running.stdin(), running.stdout(), running.stderr())
        else {
            running.end();
            return Err(std::io::Error::other("Codex's pipes could not be opened."));
        };
        let (to_codex, from_codex) = mpsc::channel::<String>();
        let (gone_tx, _) = watch::channel(false);
        let inner = Arc::new(Inner {
            to_codex: Mutex::new(Some(to_codex)),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            gone: AtomicBool::new(false),
            gone_tx,
        });
        let writer = std::thread::spawn(move || write_loop(stdin, from_codex));
        drop(std::thread::spawn(move || stderr_loop(stderr)));
        let (incoming_tx, incoming) = mpsc::channel::<Incoming>();
        drop(std::thread::spawn({
            let inner = Arc::clone(&inner);
            move || listen_loop(listener, incoming, inner)
        }));
        let running = Arc::new(Mutex::new(running));
        let (exit_tx, exited) = mpsc::channel::<()>();
        let waiter = {
            let running = Arc::clone(&running);
            let inner = Arc::clone(&inner);
            std::thread::spawn(move || watch_loop(running, exit_tx, inner))
        };
        let reader = {
            let inner = Arc::clone(&inner);
            std::thread::spawn(move || read_loop(stdout, inner, incoming_tx))
        };
        Ok(CodexWire {
            inner,
            running,
            exited: Mutex::new(Some(exited)),
            threads: vec![writer, reader, waiter],
        })
    }

    /// Sends a request to Codex and waits up to `wait` for its answer. Gives the answer's
    /// `result`. Blocks, so it is not for a runtime's own threads.
    pub(crate) fn request(
        &self,
        method: &str,
        params: Value,
        wait: Duration,
    ) -> Result<Value, WireError> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (answer_tx, answer_rx) = mpsc::sync_channel(1);
        {
            let mut pending = lock(&self.inner.pending);
            if self.inner.gone.load(Ordering::Acquire) {
                return Err(WireError::Gone);
            }
            pending.insert(id, Waiter::Blocking(answer_tx));
        }
        if !self
            .inner
            .send(json!({"id": id, "method": method, "params": params}))
        {
            lock(&self.inner.pending).remove(&id);
            return Err(WireError::Gone);
        }
        match answer_rx.recv_timeout(wait) {
            Ok(answer) => answer.into_result(),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(WireError::Gone),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Take the request back. When the answer was sent just as the time ran out,
                // it is already on its way and is taken here.
                let taken = lock(&self.inner.pending).remove(&id);
                if taken.is_none()
                    && let Ok(answer) = answer_rx.try_recv()
                {
                    return answer.into_result();
                }
                Err(WireError::TookTooLong)
            }
        }
    }

    /// Sends a notification to Codex. There is no answer. A `params` of `Value::Null` is
    /// left out of the line. False when the line is closed.
    pub(crate) fn notify(&self, method: &str, params: Value) -> bool {
        let mut message = json!({"method": method});
        if !params.is_null() {
            message["params"] = params;
        }
        self.inner.send(message)
    }

    /// Sends a request to Codex and awaits its answer for up to `wait`, without blocking a
    /// runtime's thread. Gives the answer's `result`.
    pub(crate) async fn request_async(
        &self,
        method: &str,
        params: Value,
        wait: Duration,
    ) -> Result<Value, WireError> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (answer_tx, mut answer_rx) = oneshot::channel();
        {
            let mut pending = lock(&self.inner.pending);
            if self.inner.gone.load(Ordering::Acquire) {
                return Err(WireError::Gone);
            }
            pending.insert(id, Waiter::Async(answer_tx));
        }
        if !self
            .inner
            .send(json!({"id": id, "method": method, "params": params}))
        {
            lock(&self.inner.pending).remove(&id);
            return Err(WireError::Gone);
        }
        match tokio::time::timeout(wait, &mut answer_rx).await {
            Ok(Ok(answer)) => answer.into_result(),
            Ok(Err(_)) => Err(WireError::Gone),
            Err(_) => {
                // Take the request back. When the answer was sent just as the time ran out,
                // it is already on its way and is taken here.
                let taken = lock(&self.inner.pending).remove(&id);
                if taken.is_none()
                    && let Ok(answer) = answer_rx.try_recv()
                {
                    return answer.into_result();
                }
                Err(WireError::TookTooLong)
            }
        }
    }

    /// Whether Codex has gone away.
    #[expect(dead_code, reason = "wave 2's adapter watches the line")]
    pub(crate) fn gone(&self) -> bool {
        self.inner.gone.load(Ordering::Acquire)
    }

    /// Waits until Codex has gone away, without blocking a runtime's thread.
    pub(crate) async fn until_gone(&self) {
        let mut gone = self.inner.gone_tx.subscribe();
        let _ = gone.wait_for(|gone| *gone).await;
    }

    /// Greets Codex with `initialize` and then `initialized`, and gives the version Codex
    /// reports for itself in its answer, when its answer names one. Blocks up to `wait`.
    pub(crate) fn handshake(&self, wait: Duration) -> Result<Option<String>, WireError> {
        let answer = self.request("initialize", initialize_params(), wait)?;
        let user_agent = answer
            .get("userAgent")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.notify("initialized", Value::Null);
        Ok(version_from_agent(user_agent))
    }

    /// Greets Codex like [`CodexWire::handshake`], without blocking a runtime's thread.
    pub(crate) async fn handshake_async(
        &self,
        wait: Duration,
    ) -> Result<Option<String>, WireError> {
        let answer = self
            .request_async("initialize", initialize_params(), wait)
            .await?;
        let user_agent = answer
            .get("userAgent")
            .and_then(Value::as_str)
            .unwrap_or_default();
        self.notify("initialized", Value::Null);
        Ok(version_from_agent(user_agent))
    }
}

/// The parameters of the request that starts a conversation with `codex app-server`.
fn initialize_params() -> Value {
    json!({
        "clientInfo": {
            "name": ORIGINATOR,
            "title": ORIGINATOR,
            "version": VERSION,
        },
        "capabilities": {"experimentalApi": true},
    })
}

/// The version a `userAgent` names after its first slash, such as `0.164.0` in
/// `Blank/0.164.0 (Mac OS 15.6.1; arm64)`.
fn version_from_agent(user_agent: &str) -> Option<String> {
    let (_, rest) = user_agent.split_once('/')?;
    let version = rest.split_whitespace().next()?;
    (!version.is_empty()).then(|| version.to_string())
}

/// What the threads of the line share.
struct Inner {
    /// Where lines for Codex's standard input go. `None` once its input is closed.
    to_codex: Mutex<Option<mpsc::Sender<String>>>,
    /// The id the next request takes.
    next_id: AtomicU64,
    /// The requests that wait for an answer, by their id.
    pending: Mutex<HashMap<u64, Waiter>>,
    /// Whether Codex is known to have gone away.
    gone: AtomicBool,
    /// Told when Codex has gone away.
    gone_tx: watch::Sender<bool>,
}

impl Inner {
    /// Writes one message to Codex as a line. False when the line is closed.
    fn send(&self, value: Value) -> bool {
        // One message is one line ending in a newline. serde_json escapes every control
        // character, and a Rust string is always valid Unicode, so a line never holds a raw
        // line break or a lone surrogate that could hang Codex's parser.
        let Ok(mut line) = serde_json::to_string(&value) else {
            return false;
        };
        line.push('\n');
        let sender = lock(&self.to_codex).clone();
        sender.is_some_and(|sender| sender.send(line).is_ok())
    }

    /// Marks Codex as gone and tells every request that still waits.
    fn mark_gone(&self) {
        self.gone.store(true, Ordering::Release);
        self.gone_tx.send_replace(true);
        let mut pending = lock(&self.pending);
        for (_, waiter) in pending.drain() {
            waiter.send(Answer::Gone);
        }
    }
}

/// What a request waits for.
enum Waiter {
    /// A blocking caller waits on this channel.
    Blocking(mpsc::SyncSender<Answer>),
    /// An awaiting caller waits on this channel.
    Async(oneshot::Sender<Answer>),
}

impl Waiter {
    /// Hands `answer` over. Never blocks: each channel has room for it or is gone.
    fn send(self, answer: Answer) {
        match self {
            Waiter::Blocking(tx) => {
                let _ = tx.send(answer);
            }
            Waiter::Async(tx) => {
                let _ = tx.send(answer);
            }
        }
    }
}

/// What came back for a request.
enum Answer {
    /// Codex answered with this result.
    Got(Value),
    /// Codex answered with this error object.
    Refused(Value),
    /// Codex went away before it answered.
    Gone,
}

impl Answer {
    /// The public outcome of a request.
    fn into_result(self) -> Result<Value, WireError> {
        match self {
            Answer::Got(value) => Ok(value),
            Answer::Refused(error) => Err(WireError::Refused(error)),
            Answer::Gone => Err(WireError::Gone),
        }
    }
}

/// Writes lines to Codex's standard input until the line closes or Codex stops reading.
fn write_loop(mut stdin: ChildStdin, lines: mpsc::Receiver<String>) {
    for line in lines {
        if stdin.write_all(line.as_bytes()).is_err() {
            break;
        }
        if stdin.flush().is_err() {
            break;
        }
    }
}

/// Reads Codex's output line by line: answers go to whoever waits for them, lines that are
/// not JSON are skipped, and notifications and requests go to the listener in order.
fn read_loop(stdout: ChildStdout, inner: Arc<Inner>, incoming: mpsc::Sender<Incoming>) {
    let mut reader = BufReader::new(stdout);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&bytes);
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        let Some(object) = value.as_object() else {
            continue;
        };
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            deliver(&inner, object);
            continue;
        };
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        match object.get("id") {
            Some(id) => {
                let _ = incoming.send(Incoming::Asked {
                    id: id.clone(),
                    method: method.to_string(),
                    params,
                });
            }
            None => {
                let _ = incoming.send(Incoming::Notified {
                    method: method.to_string(),
                    params,
                });
            }
        }
    }
    inner.mark_gone();
}

/// Hands what Codex sends to `listener` in order and sends its answers back by id.
fn listen_loop(
    mut listener: Box<dyn Listener>,
    incoming: mpsc::Receiver<Incoming>,
    inner: Arc<Inner>,
) {
    while let Ok(item) = incoming.recv() {
        match item {
            Incoming::Notified { method, params } => listener.notified(&method, params),
            Incoming::Asked { id, method, params } => {
                let answer = match listener.asked(&method, params) {
                    Some(result) => json!({"id": id, "result": result}),
                    None => json!({
                        "id": id,
                        "error": {"code": -32601, "message": format!("No method named {method}.")},
                    }),
                };
                let _ = inner.send(answer);
            }
        }
    }
}

/// Hands an answer from Codex to the request with its id, when one waits.
fn deliver(inner: &Inner, message: &serde_json::Map<String, Value>) {
    let Some(id) = message.get("id").and_then(Value::as_u64) else {
        return;
    };
    let answer = if let Some(error) = message.get("error") {
        Answer::Refused(error.clone())
    } else if let Some(result) = message.get("result") {
        Answer::Got(result.clone())
    } else {
        return;
    };
    let mut pending = lock(&inner.pending);
    if let Some(waiter) = pending.remove(&id) {
        waiter.send(answer);
    }
}

/// Reads Codex's error output to its end and logs each line, shortened.
fn stderr_loop(stderr: ChildStderr) {
    let mut reader = BufReader::new(stderr);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&bytes);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        eprintln!("codex: {}", shortened(line, LOG_MOST));
    }
}

/// `line` cut to at most `most` characters, marked with three dots when it was cut.
fn shortened(line: &str, most: usize) -> String {
    match line.char_indices().nth(most) {
        Some((at, _)) => format!("{}...", &line[..at]),
        None => line.to_string(),
    }
}

/// Waits for Codex to end and tells `exited` once it has.
fn watch_loop(
    running: Arc<Mutex<crate::programs::Running>>,
    exited: mpsc::Sender<()>,
    inner: Arc<Inner>,
) {
    loop {
        let status = lock(&running).try_wait();
        match status {
            Ok(Some(_)) => {
                let _ = exited.send(());
                break;
            }
            Ok(None) => std::thread::sleep(WATCH_WAIT),
            Err(_) => break,
        }
    }
    inner.mark_gone();
}

/// Locks `mutex`, even when a thread that held it broke down.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Drop for CodexWire {
    fn drop(&mut self) {
        // Close Codex's input so it can stop by itself.
        lock(&self.inner.to_codex).take();
        let _ = lock(&self.exited)
            .take()
            .is_some_and(|exited| exited.recv_timeout(END_WAIT).is_ok());
        lock(&self.running).end();
        self.inner.mark_gone();
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
    }
}
