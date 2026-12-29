//! A Blank server of the app's own, on this computer.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_protocol::{Boot, PROTOCOL_VERSION, Ready, SERVER_FLAG, SignInService};
use rand::RngExt;
use rand::distr::Alphanumeric;
use tokio::sync::watch;

use crate::{Connection, Notices};

/// Starts `command` without any console window showing on Windows.
#[cfg(target_os = "windows")]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Starts `command` normally on systems without a console window flag.
#[cfg(not(target_os = "windows"))]
fn hide_console(_command: &mut Command) {}

/// How long the server may take to say that it listens.
const READY_WAIT: Duration = Duration::from_secs(10);

/// How long the server may take to stop. It stops its database first, which takes about a
/// second, and waits for one that is still starting.
const STOP_WAIT: Duration = Duration::from_secs(8);

/// How often the thread that watches a server's child looks whether it ended.
const WATCH_STEP: Duration = Duration::from_millis(20);

/// How many times Blank starts its server again in a span of time.
const MOST_RESTARTS: usize = 3;

/// How long a span of restarts lasts.
const RESTART_SPAN: Duration = Duration::from_secs(10 * 60);

/// What a server of the app's own is started with. `None` is the normal choice for each.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Setup {
    /// The workspace's folder.
    pub state_dir: Option<PathBuf>,
    /// Where the database's programs are kept.
    pub install_dir: Option<PathBuf>,
    /// The AI that what people ask for runs on, by the name of its adapter.
    pub agent: Option<String>,
    /// The AIs a person can choose from, by the names of their adapters, in the order
    /// offered. `None` is the normal ones. A single AI in `agent` is the only one offered
    /// instead.
    pub offered: Option<Vec<String>>,
    /// The sign-in service the server asks people to sign in with. `None` asks for no
    /// sign-in.
    pub sign_in: Option<SignInService>,
    /// A copy file to open in the place of what is here before the server opens anything.
    pub open_copy: Option<PathBuf>,
    /// The id of the person's wish to open that copy, new for each try.
    pub open_copy_id: Option<String>,
    /// What the throwaway setup preview workspace is made from, when this server opens one.
    pub preview: Option<blank_protocol::SetupPreview>,
}

/// A Blank server that runs as a process of its own for as long as this is kept.
pub struct LocalServer {
    /// The program started as the server, and started again when it ends unexpectedly.
    program: PathBuf,
    /// What the server is started with, both at first and when it starts again.
    setup: Setup,
    child: Arc<Mutex<Child>>,
    /// Closing it is how the server is told to stop.
    stdin: Option<ChildStdin>,
    port: u16,
    secret: String,
    /// Whether this server was asked to stop, so its child ending is not noticed.
    stopping: Arc<AtomicBool>,
    /// Tells when the child ended without being asked to stop.
    ended: watch::Sender<bool>,
}

impl LocalServer {
    /// Starts `program` as a Blank server and waits until it listens, which takes a moment.
    /// The workspace itself opens afterwards, and the server says how that went.
    pub fn start(program: &Path, setup: Setup) -> anyhow::Result<LocalServer> {
        let mut command = Command::new(program);
        command
            .arg(SERVER_FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        hide_console(&mut command);
        let mut child = command
            .spawn()
            .with_context(|| format!("start {}", program.display()))?;
        let stdin = child.stdin.take();
        // From here on dropping `server` stops the process, whatever goes wrong.
        let child = Arc::new(Mutex::new(child));
        let stopping = Arc::new(AtomicBool::new(false));
        let (ended, _) = watch::channel(false);
        let mut server = LocalServer {
            program: program.to_path_buf(),
            setup,
            child,
            stdin,
            port: 0,
            secret: new_secret(),
            stopping,
            ended,
        };
        server.port = server.boot()?;
        let child = server.child.clone();
        let stopping = server.stopping.clone();
        let ended = server.ended.clone();
        std::thread::Builder::new()
            .name("blank-server-watch".to_string())
            .spawn(move || watch_child(child, stopping, ended))
            .context("start the thread that watches the server")?;
        Ok(server)
    }

    /// Hands the server its first line and waits for the port it listens on.
    fn boot(&mut self) -> anyhow::Result<u16> {
        let boot = Boot {
            secret: self.secret.clone(),
            state_dir: self.setup.state_dir.clone(),
            install_dir: self.setup.install_dir.clone(),
            agent: self.setup.agent.clone(),
            offered: self.setup.offered.clone(),
            sign_in: self.setup.sign_in.clone(),
            open_copy: self.setup.open_copy.clone(),
            open_copy_id: self.setup.open_copy_id.clone(),
            preview: self.setup.preview.clone(),
        };
        let mut line = serde_json::to_string(&boot).context("write the server's first line")?;
        line.push('\n');
        let stdin = self
            .stdin
            .as_mut()
            .context("reach the server's standard input")?;
        stdin
            .write_all(line.as_bytes())
            .context("write the server's first line")?;
        stdin.flush().context("write the server's first line")?;

        let stdout = self
            .child
            .lock()
            .unwrap()
            .stdout
            .take()
            .context("reach the server's standard output")?;
        let (said, heard) = mpsc::channel();
        std::thread::Builder::new()
            .name("blank-server-output".to_string())
            .spawn(move || {
                // Only the first line is waited for. The rest is read and dropped, so that
                // the server never waits on a full pipe.
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    said.send(line).ok();
                }
            })
            .context("start the thread that reads the server's output")?;
        let line = heard
            .recv_timeout(READY_WAIT)
            .context("The Blank server did not say that it listens.")?;
        let ready: Ready =
            serde_json::from_str(&line).context("understand the Blank server's first line")?;
        anyhow::ensure!(
            ready.protocol == PROTOCOL_VERSION,
            "This copy of Blank and its server speak different versions of the Blank protocol."
        );
        Ok(ready.port)
    }

    /// The port the server listens on, on this computer only.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The process id of the child this server started.
    pub fn pid(&self) -> u32 {
        self.child.lock().unwrap().id()
    }

    /// Stops this server from being asked to open a copy again when it starts again.
    pub fn forget_open_copy(&mut self) {
        self.setup.open_copy = None;
        self.setup.open_copy_id = None;
    }

    /// What the server asks to be shown before it lets anyone in.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// Connects to the server. Blocks for a moment.
    pub fn connect(&self) -> anyhow::Result<(Connection, Notices)> {
        Connection::open(self.port, &self.secret)
    }

    /// Keeps watch for the server's child ending without having been asked to stop.
    pub fn ended(&self) -> Ended {
        Ended(self.ended.subscribe())
    }

    /// Starts the server again with the same setup after the last one ended, and connects to
    /// it. Blocks for a moment.
    pub fn restart(&mut self) -> anyhow::Result<(Connection, Notices)> {
        self.stop();
        let next = LocalServer::start(&self.program, self.setup.clone())?;
        *self = next;
        self.connect()
    }

    /// Tells the server to stop by closing its standard input, and waits until it has. Blocks
    /// for about a second. A server that takes too long is killed. Returns whether it stopped
    /// by itself.
    pub fn stop(&mut self) -> bool {
        self.stopping.store(true, Ordering::SeqCst);
        self.stdin = None;
        let deadline = Instant::now() + STOP_WAIT;
        loop {
            let waited = self.child.lock().unwrap().try_wait();
            match waited {
                Ok(Some(_)) => return true,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(WATCH_STEP);
                }
                _ => break,
            }
        }
        tracing::warn!("the Blank server did not stop in time");
        let mut child = self.child.lock().unwrap();
        child.kill().ok();
        child.wait().ok();
        false
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A record of when Blank started its server again, so that it does so at most three times
/// in ten minutes.
#[derive(Debug, Default)]
pub struct Restarts {
    /// When the server was started again, oldest first.
    at: VecDeque<Instant>,
}

impl Restarts {
    /// A record that has started the server again no times yet.
    pub fn new() -> Restarts {
        Restarts::default()
    }

    /// Whether the server may be started again now. Records the restart when it may.
    pub fn allow(&mut self, now: Instant) -> bool {
        while self
            .at
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RESTART_SPAN)
        {
            self.at.pop_front();
        }
        if self.at.len() >= MOST_RESTARTS {
            return false;
        }
        self.at.push_back(now);
        true
    }
}

/// Waits until a server's child ends without having been asked to stop.
pub struct Ended(watch::Receiver<bool>);

impl Ended {
    /// Waits until the server's child ended without being asked to stop, or returns at once
    /// when it has ended already.
    pub async fn wait(mut self) {
        loop {
            let ended = *self.0.borrow();
            if ended {
                return;
            }
            if self.0.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Watches a server's child, and tells when it ended without being asked to stop.
fn watch_child(child: Arc<Mutex<Child>>, stopping: Arc<AtomicBool>, ended: watch::Sender<bool>) {
    loop {
        let waited = {
            let mut child = match child.lock() {
                Ok(child) => child,
                Err(_) => return,
            };
            child.try_wait()
        };
        match waited {
            Ok(Some(_)) => {
                if !stopping.load(Ordering::SeqCst) {
                    ended.send_replace(true);
                }
                return;
            }
            Ok(None) => std::thread::sleep(WATCH_STEP),
            Err(_) => return,
        }
    }
}

/// A secret nobody can guess, new for each server.
fn new_secret() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}
