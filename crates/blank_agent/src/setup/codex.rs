//! Setting up Codex: finding its program and saying how it stands on this computer.

use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use blank_core::{AiStanding, AiState};

#[cfg(unix)]
use crate::claude_setup::{INSTALL_WAIT, SIGN_IN_WAIT, new_run_folder, run, run_page};
use crate::{LookStop, SetupEnd};

/// What a person calls Codex.
const NAME: &str = "Codex";

/// The line OpenAI publishes to install Codex. Nothing from outside the code is ever put
/// into it.
#[cfg(unix)]
const INSTALL_LINE: &str =
    "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh";

/// The line a person types in a terminal to sign in to Codex.
const SIGN_IN: &str = "codex login";

/// The address of the web page that tells how to install Codex.
const SETUP_PAGE: &str = "https://developers.openai.com/codex/cli/";

/// How long a command that tells how Codex stands may take.
const LOOK_WAIT: Duration = Duration::from_secs(10);

/// How much of such a command's output is read at most, in bytes.
const LOOK_OUTPUT: usize = 16 * 1024;

/// How often the adapter checks whether such a command has ended.
const LOOK_STEP: Duration = Duration::from_millis(5);

/// How long the reader of such a command gets to see its end after the program was killed.
const LOOK_GRACE: Duration = Duration::from_millis(500);

/// The oldest version of Codex this copy of Blank can talk to.
const OLDEST: (u32, u32, u32) = (0, 156, 0);

/// Says how Codex stands on this computer, without opening a session or asking an AI model
/// anything. `given` names the program to look at instead of the real one. Gives `None` when
/// `stop` tells it to give up. Blocks.
pub(crate) fn standing(given: Option<&Path>, stop: &LookStop) -> Option<AiStanding> {
    if stop.stopped() {
        return None;
    }
    let Some(path) = super::codex_program(given) else {
        return Some(standing_of(AiState::NotInstalled, None));
    };
    let version = version_of(&path, stop);
    if stop.stopped() {
        return None;
    }
    let state = match version.as_deref().and_then(parsed_version) {
        None => AiState::Unknown,
        Some(parsed) if parsed < OLDEST => AiState::NotInstalled,
        Some(_) => sign_in_of(&path, stop),
    };
    if stop.stopped() {
        return None;
    }
    Some(standing_of(state, version))
}

/// How the sign-in stands from what Codex prints for `login status` and how it ends. A
/// ChatGPT sign-in and an API key both count as signed in.
fn sign_in_of(path: &Path, stop: &LookStop) -> AiState {
    let Some(answer) = ask(path, &["login", "status"], LOOK_WAIT, stop) else {
        return AiState::Unknown;
    };
    let said = format!("{}\n{}", answer.output, answer.error).to_ascii_lowercase();
    if answer.success
        && !said.contains("not logged in")
        && (said.contains("logged in") || said.contains("api key configured"))
    {
        AiState::Ready
    } else if !answer.success && said.contains("not logged in") {
        AiState::NotSignedIn
    } else {
        AiState::Unknown
    }
}

/// The major, minor and patch numbers of `version`, when it has them.
fn parsed_version(version: &str) -> Option<(u32, u32, u32)> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// The standing of Codex with this state and version.
fn standing_of(state: AiState, version: Option<String>) -> AiStanding {
    AiStanding {
        adapter: crate::CODEX.to_string(),
        name: NAME.to_string(),
        state,
        version,
        sign_in: Some(SIGN_IN.to_string()),
        setup_page: Some(SETUP_PAGE.to_string()),
    }
}

/// The version Codex's program says, when it says one and ends cleanly.
fn version_of(path: &Path, stop: &LookStop) -> Option<String> {
    let answer = ask(path, &["--version"], LOOK_WAIT, stop)?;
    if !answer.success {
        return None;
    }
    let token = answer.output.split_whitespace().last()?;
    let version = token.trim_start_matches('v');
    version
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_digit())
        .then(|| version.to_string())
}

/// What a command that tells how Codex stands said: whether it ended cleanly, and what it
/// printed on its outputs, each read up to a small fixed amount.
struct Answer {
    success: bool,
    output: String,
    error: String,
}

/// Runs one command that tells how Codex stands and gives what it said when it ended within
/// `wait`. Kills and reaps the program when it takes too long, prints too much, or `stop`
/// tells it to give up. Blocks.
fn ask(path: &Path, args: &[&str], wait: Duration, stop: &LookStop) -> Option<Answer> {
    if stop.stopped() {
        return None;
    }
    let mut command = Command::new(path);
    command.args(args);
    super::add_program_folder(&mut command, path);
    super::hide_console(&mut command);
    let mut child = crate::programs::start(
        command,
        crate::programs::Pipes {
            stdin: Stdio::null(),
            stdout: Stdio::piped(),
            stderr: Stdio::piped(),
        },
    )
    .ok()?;
    let (Some(stdout), Some(stderr)) = (child.stdout(), child.stderr()) else {
        child.end();
        return None;
    };
    let out = reading(stdout);
    let err = reading(stderr);
    let deadline = Instant::now() + wait;
    let mut status = None;
    let mut got_out: Option<Option<String>> = None;
    let mut got_err: Option<Option<String>> = None;
    loop {
        if stop.stopped() {
            child.end();
            // Leave the threads that read the outputs to end by themselves when the
            // outputs close. Joining them could wait forever if the program left a child
            // behind.
            return None;
        }
        poll(&out, &mut got_out);
        poll(&err, &mut got_err);
        if matches!(&got_out, Some(None)) || matches!(&got_err, Some(None)) {
            child.end();
            return None;
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(done)) => status = Some(done),
                Ok(None) => {}
                Err(_) => {
                    child.end();
                    return None;
                }
            }
        }
        if status.is_some() && got_out.is_some() && got_err.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(LOOK_STEP);
    }
    child.end();
    if stop.stopped() {
        return None;
    }
    let until = Instant::now() + LOOK_GRACE;
    if got_out.is_none()
        && let Ok(read) = out.recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        got_out = Some(read);
    }
    if got_err.is_none()
        && let Ok(read) = err.recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        got_err = Some(read);
    }
    let status = status?;
    let output = got_out.flatten()?;
    let error = got_err.flatten()?;
    Some(Answer {
        success: status.success(),
        output,
        error,
    })
}

/// Reads `stream` to its end, throwing away what goes above `LOOK_OUTPUT`, and sends what it
/// read through the returned channel: `Some` with the words, or `None` when it read too much
/// or failed. The thread that reads is left to end by itself.
fn reading(mut stream: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<Option<String>> {
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0u8; 1024];
        let read = loop {
            match stream.read(&mut chunk) {
                Ok(0) => break Some(String::from_utf8_lossy(&kept).into_owned()),
                Ok(n) if kept.len() + n <= LOOK_OUTPUT => kept.extend_from_slice(&chunk[..n]),
                Ok(_) | Err(_) => break None,
            }
        };
        let _ = said.send(read);
    });
    heard
}

/// Takes one read from `heard` into `slot` once it arrives.
fn poll(heard: &std::sync::mpsc::Receiver<Option<String>>, slot: &mut Option<Option<String>>) {
    if slot.is_some() {
        return;
    }
    match heard.try_recv() {
        Ok(read) => *slot = Some(read),
        Err(std::sync::mpsc::TryRecvError::Empty) => {}
        Err(std::sync::mpsc::TryRecvError::Disconnected) => *slot = Some(None),
    }
}

/// Installs Codex with OpenAI's own installer, or with `installer` when it is given.
/// Blocks.
#[cfg(unix)]
pub(crate) fn install(installer: Option<&Path>, stop: &LookStop) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    let home = crate::programs::home();
    let ended = match installer {
        Some(program) => run(program, &[], home.as_deref(), INSTALL_WAIT, stop, false),
        None => run(
            Path::new("/bin/sh"),
            &["-c", INSTALL_LINE],
            home.as_deref(),
            INSTALL_WAIT,
            stop,
            false,
        ),
    };
    crate::programs::forget_found("codex");
    ended
}

/// Installs Codex with OpenAI's own installer.
#[cfg(windows)]
pub(crate) fn install(installer: Option<&Path>, stop: &LookStop) -> SetupEnd {
    crate::windows::codex_install(installer, stop)
}

/// Starts Codex's own sign-in in a new empty folder of its own, and removes that folder
/// when the run is over however it ended. Blocks.
#[cfg(unix)]
pub(crate) fn sign_in(given: Option<&Path>, stop: &LookStop) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    let Some(path) = super::codex_program(given) else {
        return SetupEnd::NotStarted;
    };
    let Some(folder) = new_run_folder("codex-sign-in") else {
        return SetupEnd::NotStarted;
    };
    let ended = run(&path, &["login"], Some(&folder), SIGN_IN_WAIT, stop, true);
    let _ = std::fs::remove_dir_all(&folder);
    ended
}

/// Starts Codex's own sign-in for a person whose browser is on another computer, and
/// reads the page its program prints into `handback`. Removes its folder when the run is
/// over however it ended. Blocks.
#[cfg(unix)]
pub(crate) fn sign_in_with_page(
    given: Option<&Path>,
    stop: &LookStop,
    handback: &crate::setup::page::Handback,
) -> SetupEnd {
    if stop.stopped() {
        handback.finish();
        return SetupEnd::Stopped;
    }
    let Some(path) = super::codex_program(given) else {
        handback.finish();
        return SetupEnd::NotStarted;
    };
    let Some(folder) = new_run_folder("codex-sign-in") else {
        handback.finish();
        return SetupEnd::NotStarted;
    };
    let ended = run_page(&path, &["login"], &folder, SIGN_IN_WAIT, stop, handback);
    handback.finish();
    let _ = std::fs::remove_dir_all(&folder);
    ended
}

/// Starts Codex's own sign-in.
#[cfg(windows)]
pub(crate) fn sign_in(given: Option<&Path>, stop: &LookStop) -> SetupEnd {
    crate::windows::codex_sign_in(given, stop)
}

/// The path of the `codex` program, or `None` when this computer has none. `given` names the
/// program to look at instead of the real one.
pub(crate) fn program(given: Option<&Path>) -> Option<PathBuf> {
    if let Some(given) = given {
        return given.is_file().then(|| given.to_path_buf());
    }
    program_here()
}

/// Finds Codex in the folders this system's installers put it in.
#[cfg(windows)]
fn program_here() -> Option<PathBuf> {
    crate::windows::codex_program()
}

/// Finds Codex in the folders this system's installers put it in.
#[cfg(not(windows))]
fn program_here() -> Option<PathBuf> {
    if crate::programs::on_machine() {
        if let Some(path) = crate::programs::find_in_ai_home(
            "codex",
            &[
                ".local/bin/codex",
                ".codex/bin/codex",
                ".npm-global/bin/codex",
                ".npm/bin/codex",
                ".volta/bin/codex",
                ".bun/bin/codex",
                ".asdf/shims/codex",
                ".local/share/fnm/aliases/default/bin/codex",
                ".nvm/current/bin/codex",
            ],
        ) {
            return Some(path);
        }
        return crate::programs::find_public("codex");
    }
    for folder in folders() {
        let candidate = folder.join("codex");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// The folders where `codex` may sit, in the order looked in: the search path, the
/// usual places a program is installed, and where Node version managers, Homebrew and npm
/// put global programs.
#[cfg(not(windows))]
fn folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        folders.extend(std::env::split_paths(&path));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        for relative in [
            ".local/bin",
            ".claude/local",
            ".codex/bin",
            ".npm-global/bin",
            ".npm/bin",
            ".volta/bin",
            ".bun/bin",
            ".asdf/shims",
            ".local/share/fnm/aliases/default/bin",
            ".nvm/current/bin",
        ] {
            folders.push(home.join(relative));
        }
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut bins: Vec<PathBuf> = versions
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path().join("bin"))
                .collect();
            bins.sort();
            bins.reverse();
            folders.extend(bins);
        }
    }
    for place in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        folders.push(PathBuf::from(place));
    }
    folders
}
