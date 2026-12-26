//! Starting and ending the AI's programs, and the login they run as on a machine.

use std::{
    ffi::OsString,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// How long asking the AI user's home may take.
const PROBE_WAIT: Duration = Duration::from_secs(5);

/// How often asking waits for its program to end.
const PROBE_STEP: Duration = Duration::from_millis(10);

/// How long a program's group gets to end after it is asked politely.
const GROUP_PATIENCE: Duration = Duration::from_secs(3);

/// How often a program's group is checked for having ended.
const GROUP_STEP: Duration = Duration::from_millis(50);

/// How long a killed program's group gets to disappear.
const KILL_PATIENCE: Duration = Duration::from_secs(2);

/// How long after a failed try the AI user may be asked for again.
const RETRY_WAIT: Duration = Duration::from_secs(30);

/// The login this server runs the AI's programs as, when it is a machine's server.
static CONFIG: OnceLock<Config> = OnceLock::new();

/// Where each AI program was found in the AI user's home during this process.
static FOUND: Mutex<Vec<(String, Option<PathBuf>)>> = Mutex::new(Vec::new());

struct Config {
    user: Option<AiUser>,
}

struct AiUser {
    name: String,
    state: Mutex<Learn>,
}

#[derive(Default)]
struct Learn {
    known: Option<(PathBuf, PathBuf, u32)>,
    last_try: Option<Instant>,
}

impl AiUser {
    /// Asks the machine about this login when it is needed, at most once every thirty
    /// seconds after a failed try.
    fn ensure(&self) -> bool {
        {
            let mut state = self.state();
            if state.known.is_some() {
                return true;
            }
            if state.last_try.is_some_and(|at| at.elapsed() < RETRY_WAIT) {
                return false;
            }
            state.last_try = Some(Instant::now());
        }
        let learned = ask_home(&self.name).and_then(|(home, uid)| {
            let folder = home.join("blank");
            make_work_folder(&self.name, &folder).map(|()| (home, folder, uid))
        });
        match learned {
            Ok(tuple) => {
                self.state().known = Some(tuple);
                true
            }
            Err(why) => {
                complain(&self.name, &why);
                false
            }
        }
    }

    fn failed(&self, why: &str) {
        complain(&self.name, why);
        let mut state = self.state();
        state.known = None;
        state.last_try = Some(Instant::now());
    }

    fn values(&self) -> Option<(PathBuf, PathBuf, u32)> {
        self.state().known.clone()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Learn> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Tells this process which login the AI's programs run as. Called once, when a machine's
/// server starts and before anything of the AI is looked for. `None` runs them as the
/// server does on a person's own computer.
pub fn run_as(user: Option<&str>) {
    let Some(name) = user.filter(|name| !name.is_empty()) else {
        let _ = CONFIG.set(Config { user: None });
        return;
    };
    let user = AiUser {
        name: name.to_string(),
        state: Mutex::new(Learn::default()),
    };
    user.ensure();
    let _ = CONFIG.set(Config { user: Some(user) });
}

/// The folder of the AI user's own where its programs start, when they run as that user.
pub fn ai_folder() -> Option<PathBuf> {
    let user = CONFIG.get()?.user.as_ref()?;
    if !user.ensure() {
        return None;
    }
    user.values().map(|(_, folder, _)| folder)
}

/// The home folder the AI's programs are started with: the AI user's on a machine, or the
/// server's own on a person's computer.
pub(crate) fn home() -> Option<PathBuf> {
    if let Some(user) = CONFIG.get().and_then(|config| config.user.as_ref()) {
        if !user.ensure() {
            return None;
        }
        return user.values().map(|(home, _, _)| home);
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Makes sure `folder` is there for a session to start in. The AI user's own folder was made
/// when the server started, and the server's login may not enter its home to make it again.
pub(crate) fn ensure_folder(folder: &Path) -> std::io::Result<()> {
    if ai_folder().is_some_and(|own| own == folder) {
        return Ok(());
    }
    std::fs::create_dir_all(folder)
}

/// Whether this server runs the AI's programs as another login.
pub(crate) fn on_machine() -> bool {
    CONFIG.get().is_some_and(|config| config.user.is_some())
}

/// Finds the program named `name` in the AI user's home, looking at `places` under it.
/// Asking the home costs a program of its own, so the answer is kept until an installation
/// through Blank asks again.
pub(crate) fn find_in_ai_home(name: &str, places: &[&str]) -> Option<PathBuf> {
    let user = CONFIG.get()?.user.as_ref()?;
    if !user.ensure() {
        return None;
    }
    if let Some((_, found)) = found_lock().iter().find(|(key, _)| key == name) {
        return found.clone();
    }
    let found = probe_home(user, places);
    found_lock().push((name.to_string(), found.clone()));
    found
}

fn probe_home(user: &AiUser, places: &[&str]) -> Option<PathBuf> {
    user.values()?;
    let mut script = String::new();
    for place in places {
        script.push_str(&format!(
            "if [ -f \"$HOME/{place}\" ]; then printf '%s\\n' \"$HOME/{place}\"; exit 0; fi\n"
        ));
    }
    script.push_str("exit 1");
    let mut command = sudo(&user.name);
    command.args(["/bin/sh", "-c", &script]);
    let (success, text) = capture_as(&user.name, command, None, PROBE_WAIT).ok()?;
    if !success {
        return None;
    }
    let found = text.trim_end_matches(['\r', '\n']);
    if found.is_empty() {
        return None;
    }
    Some(PathBuf::from(found))
}

/// Forgets where the AI user's home held `name`, so it is asked for again.
pub(crate) fn forget_found(name: &str) {
    found_lock().retain(|(key, _)| key != name);
}

fn found_lock() -> std::sync::MutexGuard<'static, Vec<(String, Option<PathBuf>)>> {
    FOUND
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Finds the program named `name` in the places everybody's login can reach.
pub(crate) fn find_public(name: &str) -> Option<PathBuf> {
    let mut folders = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        folders
            .extend(std::env::split_paths(&path).filter(|folder| !folder.as_os_str().is_empty()));
    }
    for place in ["/usr/local/bin", "/usr/bin", "/bin"] {
        folders.push(PathBuf::from(place));
    }
    folders
        .into_iter()
        .map(|folder| folder.join(name))
        .find(|candidate| candidate.is_file())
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
    #[cfg(unix)]
    as_user: bool,
    ended: bool,
}

/// The pipes a program is started with.
pub(crate) struct Pipes {
    pub(crate) stdin: Stdio,
    pub(crate) stdout: Stdio,
    pub(crate) stderr: Stdio,
}

/// Starts `command`, which leads a group of its own on Unix.
pub(crate) fn start(mut command: Command, pipes: Pipes) -> std::io::Result<Running> {
    if let Some(user) = CONFIG.get().and_then(|config| config.user.as_ref()) {
        return start_as_user(user, command, pipes);
    }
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
        #[cfg(unix)]
        as_user: false,
        ended: false,
    })
}

/// Starts `command` as the AI user, with only the environment that user's programs get.
fn start_as_user(user: &AiUser, command: Command, pipes: Pipes) -> std::io::Result<Running> {
    if !user.ensure() {
        return Err(not_set_up());
    }
    let Some((home, folder, _uid)) = user.values() else {
        return Err(not_set_up());
    };
    let folder = command.get_current_dir().unwrap_or(&folder);
    let program = PathBuf::from(command.get_program());
    let args: Vec<OsString> = command.get_args().map(OsString::from).collect();
    let mut envs: Vec<OsString> = Vec::new();
    for (name, value) in command.get_envs() {
        let Some(value) = value else {
            continue;
        };
        let name_text = name.to_string_lossy();
        if matches!(name_text.as_ref(), "HOME" | "PATH" | "LANG" | "TZ") {
            continue;
        }
        let mut assignment = OsString::new();
        assignment.push(name);
        assignment.push("=");
        assignment.push(value);
        envs.push(assignment);
    }
    let mut wrapped = sudo(&user.name);
    wrapped
        .arg("/usr/bin/env")
        .arg("-i")
        .arg("-C")
        .arg(folder)
        .arg(format!("HOME={}", home.display()))
        .arg(format!("PATH={}", program_path(&home, &program)))
        .arg(format!("LANG={}", env_or("LANG", "C.UTF-8")))
        .arg(format!("TZ={}", env_or("TZ", "UTC")))
        .args(envs)
        .arg(&program)
        .args(args)
        .stdin(pipes.stdin)
        .stdout(pipes.stdout)
        .stderr(pipes.stderr);
    #[cfg(unix)]
    let (child, group) = {
        use std::os::unix::process::CommandExt;
        wrapped.process_group(0);
        let child = match wrapped.spawn() {
            Ok(child) => child,
            Err(error) => return start_failed(user, error),
        };
        let group = child.id() as i32;
        (child, group)
    };
    #[cfg(not(unix))]
    let child = match wrapped.spawn() {
        Ok(child) => child,
        Err(error) => return start_failed(user, error),
    };
    Ok(Running {
        child,
        exited: None,
        #[cfg(unix)]
        group,
        #[cfg(unix)]
        as_user: true,
        ended: false,
    })
}

/// Notes that the AI user's programs could not be started and gives the failure.
fn start_failed(user: &AiUser, error: std::io::Error) -> std::io::Result<Running> {
    user.failed(&format!("sudo could not be started: {error}"));
    Err(not_set_up())
}

fn not_set_up() -> std::io::Error {
    std::io::Error::other("the machine is not set up right")
}

/// The plain search path an AI user's program gets: its own `.local/bin` first, then the
/// program's own folder, then the places for everybody.
fn program_path(home: &Path, program: &Path) -> String {
    let mut folders = vec![home.join(".local/bin")];
    if let Some(folder) = program.parent() {
        folders.push(folder.to_path_buf());
    }
    for place in ["/usr/local/bin", "/usr/bin", "/bin"] {
        folders.push(PathBuf::from(place));
    }
    let mut path = Vec::new();
    for folder in folders {
        let text = folder.to_string_lossy().into_owned();
        if !path.contains(&text) {
            path.push(text);
        }
    }
    path.join(":")
}

fn env_or(name: &str, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_string())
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
        if self.ended {
            return;
        }
        self.ended = true;
        #[cfg(unix)]
        {
            let _ = self.try_wait();
            if self.exited.is_some() && !self.group_alive() {
                return;
            }
            let _ = self.kill_group("-TERM");
            if self.wait_until_gone(GROUP_PATIENCE) {
                return;
            }
            let _ = self.kill_group("-KILL");
            if self.wait_until_gone(KILL_PATIENCE) {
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
            if self.exited.is_none() {
                crate::windows::end_program(&mut self.child);
                let deadline = Instant::now() + KILL_PATIENCE;
                while self.exited.is_none() && Instant::now() < deadline {
                    let _ = self.try_wait();
                    std::thread::sleep(GROUP_STEP);
                }
            }
        }
    }

    #[cfg(unix)]
    fn wait_until_gone(&mut self, patience: Duration) -> bool {
        let deadline = Instant::now() + patience;
        loop {
            let _ = self.try_wait();
            if self.exited.is_some() && !self.group_alive() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(GROUP_STEP);
        }
    }

    /// Tells this program's group to end with `signal`, as its own login when it was started
    /// as that login, or with `-0` asks whether it is still there.
    #[cfg(unix)]
    fn kill_group(&self, signal: &str) -> Option<bool> {
        let mut command = if self.as_user {
            let user = CONFIG.get()?.user.as_ref()?;
            let mut command = sudo(&user.name);
            command.arg("/bin/kill");
            command
        } else {
            Command::new("/bin/kill")
        };
        command
            .arg(signal)
            .arg("--")
            .arg(format!("-{}", self.group))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()
            .map(|status| status.success())
    }

    #[cfg(unix)]
    fn group_alive(&self) -> bool {
        self.kill_group("-0") == Some(true)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if !self.ended {
            self.end();
        }
    }
}

/// A command that runs another program as `user` with no password and with that user's home.
fn sudo(user: &str) -> Command {
    let mut command = Command::new("sudo");
    command.args(["-n", "-H", "-u", user, "--"]);
    command
}

/// Asks the AI user's shell where its home folder is and which login id it has.
fn ask_home(user: &str) -> Result<(PathBuf, u32), String> {
    let script = "printf '%s\\n' \"$HOME\" \"$(/usr/bin/id -u)\"";
    let mut command = sudo(user);
    command.args(["/bin/sh", "-c", script]);
    let (success, text) = capture_as(user, command, None, PROBE_WAIT)
        .map_err(|why| format!("sudo could not be run: {why}"))?;
    if !success {
        return Err("sudo refused or asked for a password".to_string());
    }
    let text = text.trim_end_matches(['\r', '\n']);
    let mut lines = text.lines();
    let home = lines.next().unwrap_or_default();
    let Some(uid) = lines
        .next()
        .and_then(|line| line.trim().parse::<u32>().ok())
    else {
        return Err("the login could not be read".to_string());
    };
    if home.is_empty() || !Path::new(home).is_absolute() {
        return Err("the home folder could not be read".to_string());
    }
    Ok((PathBuf::from(home), uid))
}

/// Makes the folder the AI's programs start in, as the AI user. A folder already there is
/// left alone.
fn make_work_folder(user: &str, folder: &Path) -> Result<(), String> {
    let mut command = sudo(user);
    command
        .args(["/bin/mkdir", "-p", "-m", "700", "--"])
        .arg(folder);
    let (success, _) = capture_as(user, command, None, PROBE_WAIT)
        .map_err(|why| format!("sudo could not be run: {why}"))?;
    if success {
        Ok(())
    } else {
        Err("the AI's folder could not be made".to_string())
    }
}

/// Runs `command` as the AI user, waiting at most `wait` for it to end, and gives whether it
/// succeeded and what it wrote on standard output. Stops its group when it takes too long.
fn capture_as(
    user: &str,
    mut command: Command,
    input: Option<&[u8]>,
    wait: Duration,
) -> Result<(bool, String), std::io::Error> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    let (mut child, group) = {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        let child = command.spawn()?;
        let group = child.id() as i32;
        (child, Some(group))
    };
    #[cfg(not(unix))]
    let (mut child, group) = (command.spawn()?, None::<i32>);
    if let Some(input) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(input);
    }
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
    loop {
        match child.try_wait() {
            Ok(Some(done)) => {
                let text = heard
                    .recv_timeout(Duration::from_secs(1))
                    .unwrap_or_default();
                return Ok((done.success(), text));
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(PROBE_STEP),
            _ => {
                stop_probe(user, &mut child, group);
                return Ok((false, String::new()));
            }
        }
    }
}

/// Compares two secrets without stopping at the first byte that differs.
pub(crate) fn same_secret(shown: &[u8], secret: &[u8]) -> bool {
    shown.len() == secret.len()
        && shown
            .iter()
            .zip(secret)
            .fold(0u8, |differs, (a, b)| differs | (a ^ b))
            == 0
}
/// Writes `content` into `path` as the AI user, readable and runnable only by that login,
/// and says whether it ended up theirs.
#[cfg(unix)]
pub(crate) fn write_private(path: &Path, content: &[u8]) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Some(user) = CONFIG.get().and_then(|config| config.user.as_ref()) else {
        return false;
    };
    if !user.ensure() {
        return false;
    }
    let Some((_, _, uid)) = user.values() else {
        return false;
    };
    let mut command = sudo(&user.name);
    command
        .args([
            "/bin/sh",
            "-c",
            "umask 077; /bin/cat > \"$1\" && /bin/chmod 700 \"$1\"",
            "sh",
        ])
        .arg(path);
    let ok = matches!(
        capture_as(&user.name, command, Some(content), PROBE_WAIT),
        Ok((true, _))
    ) && std::fs::metadata(path)
        .is_ok_and(|meta| meta.uid() == uid && (meta.mode() & 0o777) == 0o700);
    if !ok {
        let _ = std::fs::remove_file(path);
    }
    ok
}

/// Stops a probe that took too long, first as this login and then as the AI user.
#[cfg(unix)]
fn stop_probe(user: &str, child: &mut Child, group: Option<i32>) {
    if let Some(group) = group {
        let _ = Command::new("/bin/kill")
            .arg("-KILL")
            .arg("--")
            .arg(format!("-{group}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if wait_for_exit(child, Duration::from_millis(200)) {
            return;
        }
        let mut command = sudo(user);
        command
            .arg("/bin/kill")
            .arg("-KILL")
            .arg("--")
            .arg(format!("-{group}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(mut killer) = command.spawn() {
            let deadline = Instant::now() + Duration::from_millis(800);
            loop {
                match killer.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => std::thread::sleep(PROBE_STEP),
                    _ => {
                        let _ = killer.kill();
                        let _ = wait_for_exit(&mut killer, Duration::from_millis(100));
                        break;
                    }
                }
            }
        }
        if wait_for_exit(child, Duration::from_millis(800)) {
            return;
        }
    }
    let _ = child.kill();
    let _ = wait_for_exit(child, Duration::from_millis(200));
}

/// Stops a probe that took too long, on systems without process groups.
#[cfg(not(unix))]
fn stop_probe(_user: &str, child: &mut Child, _group: Option<i32>) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Waits at most `wait` for `child` to end and be collected.
fn wait_for_exit(child: &mut Child, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(PROBE_STEP),
            Ok(None) => return false,
            Err(_) => return true,
        }
    }
}
