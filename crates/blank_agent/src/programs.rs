//! Starting and ending the AI's programs, and the login they run as on a machine.

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};

/// How long asking the AI user's home may take.
const PROBE_WAIT: Duration = Duration::from_secs(5);

/// How often asking waits for its program to end.
const PROBE_STEP: Duration = Duration::from_millis(10);

/// How long a program's group gets to end after it is asked politely.
const GROUP_PATIENCE: Duration = Duration::from_secs(3);

/// How often a program's group is checked for having ended.
const GROUP_STEP: Duration = Duration::from_millis(25);

/// How long a killed program's group gets to disappear.
const KILL_PATIENCE: Duration = Duration::from_secs(2);

/// The login this server runs the AI's programs as, when it is a machine's server.
static CONFIG: OnceLock<Config> = OnceLock::new();

struct Config {
    user: Option<AiUser>,
}

struct AiUser {
    home: PathBuf,
    folder: PathBuf,
}

/// Tells this process which login the AI's programs run as. Called once, when a machine's
/// server starts and before anything of the AI is looked for. `None` runs them as the
/// server does on a person's own computer.
pub fn run_as(user: Option<&str>) {
    let Some(name) = user.filter(|name| !name.is_empty()) else {
        let _ = CONFIG.set(Config { user: None });
        return;
    };
    let user = match ask_home(name) {
        Ok(home) => {
            let folder = home.join("blank");
            match make_work_folder(name, &folder) {
                Ok(()) => Some(AiUser { home, folder }),
                Err(why) => {
                    complain(name, &why);
                    None
                }
            }
        }
        Err(why) => {
            complain(name, &why);
            None
        }
    };
    let _ = CONFIG.set(Config { user });
}

/// The folder of the AI user's own where its programs start, when they run as that user.
pub fn ai_folder() -> Option<PathBuf> {
    CONFIG.get()?.user.as_ref().map(|user| user.folder.clone())
}

/// The home folder the AI's programs are started with: the AI user's on a machine, or the
/// server's own on a person's computer.
pub(crate) fn home() -> Option<PathBuf> {
    if let Some(user) = CONFIG.get().and_then(|config| config.user.as_ref()) {
        return Some(user.home.clone());
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Tells the server's log plainly that the machine is not set up right and which login
/// failed.
fn complain(user: &str, why: &str) {
    eprintln!("the machine is not set up right: the AI cannot be used as {user}: {why}");
}

/// A started program and the group it leads.
pub(crate) struct Running {
    child: Child,
    exited: Option<ExitStatus>,
    #[cfg(unix)]
    group: i32,
}

/// The pipes a program is started with.
pub(crate) struct Pipes {
    pub(crate) stdin: Stdio,
    pub(crate) stdout: Stdio,
    pub(crate) stderr: Stdio,
}

/// Starts `command`, which leads a group of its own on Unix.
pub(crate) fn start(mut command: Command, pipes: Pipes) -> std::io::Result<Running> {
    command
        .stdin(pipes.stdin)
        .stdout(pipes.stdout)
        .stderr(pipes.stderr);
    #[cfg(unix)]
    let (child, group) = {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        let child = command.spawn()?;
        let group = child.id() as i32;
        (child, group)
    };
    #[cfg(not(unix))]
    let child = command.spawn()?;
    Ok(Running {
        child,
        exited: None,
        #[cfg(unix)]
        group,
    })
}

impl Running {
    pub(crate) fn stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    pub(crate) fn stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub(crate) fn stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub(crate) fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        if let Some(status) = self.exited {
            return Ok(Some(status));
        }
        let status = self.child.try_wait()?;
        if let Some(status) = status {
            self.exited = Some(status);
        }
        Ok(status)
    }

    /// Ends the program and its whole group: politely first, then for good, and never waits
    /// for ever.
    pub(crate) fn end(&mut self) {
        #[cfg(unix)]
        {
            let _ = self.try_wait();
            if self.exited.is_some() && !group_alive(self.group) {
                return;
            }
            let _ = kill_group(self.group, "-TERM");
            if self.wait_until_gone(GROUP_PATIENCE) {
                return;
            }
            let _ = kill_group(self.group, "-KILL");
            if self.wait_until_gone(KILL_PATIENCE) || self.exited.is_some() {
                return;
            }
            let _ = self.child.kill();
            let deadline = Instant::now() + KILL_PATIENCE;
            while self.exited.is_none() && Instant::now() < deadline {
                let _ = self.try_wait();
                std::thread::sleep(GROUP_STEP);
            }
        }
        #[cfg(not(unix))]
        {
            crate::windows::end_program(&mut self.child);
            let deadline = Instant::now() + KILL_PATIENCE;
            while self.exited.is_none() && Instant::now() < deadline {
                let _ = self.try_wait();
                std::thread::sleep(GROUP_STEP);
            }
        }
    }

    #[cfg(unix)]
    fn wait_until_gone(&mut self, patience: Duration) -> bool {
        let deadline = Instant::now() + patience;
        loop {
            let _ = self.try_wait();
            if self.exited.is_some() && !group_alive(self.group) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(GROUP_STEP);
        }
    }
}

/// Tells the process group `group` to end with `signal`, or with `-0` asks whether it is
/// still there.
#[cfg(unix)]
fn kill_group(group: i32, signal: &str) -> Option<bool> {
    Command::new("/bin/kill")
        .arg(signal)
        .arg(format!("-{group}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .map(|status| status.success())
}

#[cfg(unix)]
fn group_alive(group: i32) -> bool {
    kill_group(group, "-0") == Some(true)
}

/// A command that runs another program as `user` with no password and with that user's home.
fn sudo(user: &str) -> Command {
    let mut command = Command::new("sudo");
    command.args(["-n", "-H", "-u", user, "--"]);
    command
}

/// Asks the AI user's shell where its home folder is.
fn ask_home(user: &str) -> Result<PathBuf, String> {
    let script = "printf '%s\\n' \"$HOME\"";
    let mut command = sudo(user);
    command
        .args(["/bin/sh", "-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (success, text) =
        capture(command, PROBE_WAIT).map_err(|why| format!("sudo could not be run: {why}"))?;
    if !success {
        return Err("sudo refused or asked for a password".to_string());
    }
    let home = text.trim_end_matches(['\r', '\n']);
    if home.is_empty() || !std::path::Path::new(home).is_absolute() {
        return Err("the home folder could not be read".to_string());
    }
    Ok(PathBuf::from(home))
}

/// Makes the folder the AI's programs start in, as the AI user. A folder already there is
/// left alone.
fn make_work_folder(user: &str, folder: &Path) -> Result<(), String> {
    let mut command = sudo(user);
    command
        .args(["/bin/mkdir", "-p", "-m", "700", "--"])
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (success, _) =
        capture(command, PROBE_WAIT).map_err(|why| format!("sudo could not be run: {why}"))?;
    if success {
        Ok(())
    } else {
        Err("the AI's folder could not be made".to_string())
    }
}

/// Runs `command`, waiting at most `wait` for it to end, and gives whether it succeeded and
/// what it wrote on standard output. Kills and reaps it when it takes too long.
fn capture(mut command: Command, wait: Duration) -> Result<(bool, String), std::io::Error> {
    let mut child = command.spawn()?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Ok((false, String::new()));
    };
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = said.send(text);
    });
    let deadline = Instant::now() + wait;
    let mut status = None;
    while status.is_none() {
        match child.try_wait() {
            Ok(Some(done)) => status = Some(done),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(PROBE_STEP),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok((false, String::new()));
            }
        }
    }
    let text = heard
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_default();
    Ok((status.is_some_and(|status| status.success()), text))
}
