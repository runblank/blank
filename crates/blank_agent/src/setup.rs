//! Setting up an AI: what Blank can do by itself, and installing a program or starting its
//! own sign-in.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::atomic::{AtomicU8, Ordering},
    time::{Duration, Instant},
};

use blank_core::{AiStanding, AiState};

use crate::{LookStop, SCRIPTED_FRESH};

pub mod codex;
pub mod page;

/// Starts `command` without any console window showing on Windows.
#[cfg(target_os = "windows")]
pub(crate) fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Starts `command` normally on systems without a console window flag.
#[cfg(not(target_os = "windows"))]
pub(crate) fn hide_console(_command: &mut Command) {}

/// Ends a started program. On Windows a program started through a `.cmd` script is ended
/// together with every program the script started.
pub(crate) fn end_program(child: &mut Child) {
    #[cfg(windows)]
    crate::windows::end_program(child);
    #[cfg(not(windows))]
    let _ = child.kill();
}

/// Puts the folder that holds `program` at the front of `command`'s search path, so a
/// program that starts its interpreter or another program by name finds it even when Blank
/// was opened with a short search path.
pub(crate) fn add_program_folder(command: &mut Command, program: &Path) {
    let Some(folder) = program.parent() else {
        return;
    };
    let mut folders = vec![folder.to_path_buf()];
    if let Some(path) = std::env::var_os("PATH") {
        folders.extend(std::env::split_paths(&path));
    }
    if let Ok(path) = std::env::join_paths(folders) {
        command.env("PATH", path);
    }
}

/// The path of the `codex` program on this computer, or `None` when there is none. `program`
/// names the program to look at instead of the real one. Usable from the whole crate.
pub(crate) fn codex_program(program: Option<&Path>) -> Option<PathBuf> {
    codex::program(program)
}

/// What Blank can do by itself to set up one AI on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offers {
    /// Whether Blank can install the AI's program.
    pub install: bool,
    /// Whether Blank can start the AI's own sign-in.
    pub sign_in: bool,
}

/// How one part of a set-up ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupEnd {
    /// Its program ended cleanly. Whether the AI now stands differently is not said here:
    /// the caller looks again with `standing_until`.
    Done,
    /// It was told to give up, and did.
    Stopped,
    /// Its program could not be started, or this AI offers no such part.
    NotStarted,
    /// Its program ended with an error.
    Failed,
    /// It was ended because it took too long.
    TookTooLong,
}

/// The names of the stand-ins that begin as not installed.
const FRESH_NAMES: [&str; 5] = [
    SCRIPTED_FRESH,
    "scripted_fresh:install-fails",
    "scripted_fresh:install-waits",
    "scripted_fresh:sign-in-fails",
    "scripted_fresh:sign-in-waits",
];

/// The bit of a fresh stand-in's standing that says its program is installed.
const INSTALLED: u8 = 1;

/// The bit of a fresh stand-in's standing that says its AI is signed in.
const SIGNED_IN: u8 = 2;

/// How long a part of a stand-in's set-up that works or fails takes.
const PART_WAIT: Duration = Duration::from_millis(300);

/// How often a stand-in checks whether it was told to give up.
const WAIT_STEP: Duration = Duration::from_millis(5);

/// The standings of the fresh stand-ins, one for each name in `FRESH_NAMES`.
static FRESH: [AtomicU8; 5] = [
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
    AtomicU8::new(0),
];

/// How one part of a fresh stand-in's set-up behaves.
enum Part {
    /// It takes a moment and works.
    Works,
    /// It takes a moment and fails.
    Fails,
    /// It waits until it is told to give up.
    Waits,
}

/// Says what Blank can do by itself to set up the AI named `agent`. An AI this copy of
/// Blank cannot run offers neither.
pub fn offers(agent: &str) -> Offers {
    if is_fresh(agent) {
        return Offers {
            install: true,
            sign_in: true,
        };
    }
    match agent {
        crate::CLAUDE | crate::CODEX => Offers {
            install: cfg!(any(unix, windows)),
            sign_in: cfg!(any(unix, windows)),
        },
        _ => Offers {
            install: false,
            sign_in: false,
        },
    }
}

/// Installs the AI's program with its maker's own installer. Blocks until the installer has
/// ended, the time is up, or `stop` says to give up. When `installer` is given, that
/// program is run (with no arguments) instead of the real installer: it is for checks.
/// Blocks, so it is not for a runtime's own threads.
pub fn install_until(agent: &str, installer: Option<&Path>, stop: &LookStop) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    if let Some(index) = fresh_index(agent) {
        return fresh_install(index, stop);
    }
    match agent {
        crate::CLAUDE => claude_install(installer, stop),
        crate::CODEX => codex::install(installer, stop),
        _ => SetupEnd::NotStarted,
    }
}

/// Starts the AI's own sign-in and blocks until it has ended, the time is up, or `stop` says
/// to give up. When `program` is given, the adapter starts that program instead of the one
/// it would normally find, as `standing_until` does. Blocks, so it is not for a runtime's
/// own threads.
pub fn sign_in_until(agent: &str, program: Option<&Path>, stop: &LookStop) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    if let Some(index) = fresh_index(agent) {
        return fresh_sign_in(index, stop);
    }
    match agent {
        crate::CLAUDE => claude_sign_in(program, stop),
        crate::CODEX => codex::sign_in(program, stop),
        _ => SetupEnd::NotStarted,
    }
}

/// Starts the AI's own sign-in for a person whose browser is on another computer, filling
/// `handback` with the page the AI's program opens and carrying what the browser brings
/// back to it. Blocks, so it is not for a runtime's own threads.
pub fn sign_in_until_with_page(
    agent: &str,
    program: Option<&Path>,
    stop: &LookStop,
    handback: &page::Handback,
) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    if let Some(index) = fresh_index(agent) {
        let ended = fresh_sign_in(index, stop);
        handback.finish();
        return ended;
    }
    match agent {
        #[cfg(unix)]
        crate::CLAUDE => crate::claude_setup::sign_in_with_page(program, stop, handback),
        #[cfg(unix)]
        crate::CODEX => codex::sign_in_with_page(program, stop, handback),
        _ => SetupEnd::NotStarted,
    }
}

/// Installs Claude Code with its maker's own installer.
#[cfg(unix)]
fn claude_install(installer: Option<&Path>, stop: &LookStop) -> SetupEnd {
    crate::claude_setup::install(installer, stop)
}

/// Installs Claude Code with its maker's own installer.
#[cfg(windows)]
fn claude_install(installer: Option<&Path>, stop: &LookStop) -> SetupEnd {
    crate::windows::claude_install(installer, stop)
}

/// Starts Claude Code's own sign-in.
#[cfg(unix)]
fn claude_sign_in(program: Option<&Path>, stop: &LookStop) -> SetupEnd {
    crate::claude_setup::sign_in(program, stop)
}

/// Starts Claude Code's own sign-in.
#[cfg(windows)]
fn claude_sign_in(program: Option<&Path>, stop: &LookStop) -> SetupEnd {
    crate::windows::claude_sign_in(program, stop)
}

/// The index of the fresh stand-in named `agent`, or `None` when it is not one.
fn fresh_index(agent: &str) -> Option<usize> {
    FRESH_NAMES.iter().position(|name| *name == agent)
}

/// Whether the AI named `agent` is one of the fresh stand-ins.
pub(crate) fn is_fresh(agent: &str) -> bool {
    fresh_index(agent).is_some()
}

/// Says how a fresh stand-in named `agent` stands. `None` when `agent` is not one.
pub(crate) fn fresh_standing(agent: &str) -> Option<AiStanding> {
    let index = fresh_index(agent)?;
    let standing = FRESH[index].load(Ordering::Acquire);
    let state = if standing & INSTALLED == 0 {
        AiState::NotInstalled
    } else if standing & SIGNED_IN == 0 {
        AiState::NotSignedIn
    } else {
        AiState::Ready
    };
    Some(AiStanding {
        adapter: agent.to_string(),
        name: crate::scripted::NAME.to_string(),
        state,
        version: None,
        sign_in: None,
        setup_page: None,
    })
}

/// How a fresh stand-in named by `index` installs its program.
fn install_part(index: usize) -> Part {
    match index {
        1 => Part::Fails,
        2 => Part::Waits,
        _ => Part::Works,
    }
}

/// How a fresh stand-in named by `index` signs in.
fn sign_in_part(index: usize) -> Part {
    match index {
        3 => Part::Fails,
        4 => Part::Waits,
        _ => Part::Works,
    }
}

/// Waits for a part of a stand-in's set-up that works or fails, or until `stop` says to
/// give up. True when the wait passed without being told.
fn pause_until(stop: &LookStop, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        if stop.stopped() {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return !stop.stopped();
        }
        std::thread::sleep(WAIT_STEP.min(deadline.saturating_duration_since(now)));
    }
}

/// Waits until `stop` says to give up.
fn wait_for_stop(stop: &LookStop) {
    while !stop.stopped() {
        std::thread::sleep(WAIT_STEP);
    }
}

/// Installs the program of the fresh stand-in named by `index`.
fn fresh_install(index: usize, stop: &LookStop) -> SetupEnd {
    let state = &FRESH[index];
    if state.load(Ordering::Acquire) & INSTALLED != 0 {
        return SetupEnd::Done;
    }
    match install_part(index) {
        Part::Works => {
            if !pause_until(stop, PART_WAIT) {
                return SetupEnd::Stopped;
            }
            state.store(INSTALLED, Ordering::Release);
            SetupEnd::Done
        }
        Part::Fails => {
            if !pause_until(stop, PART_WAIT) {
                return SetupEnd::Stopped;
            }
            SetupEnd::Failed
        }
        Part::Waits => {
            wait_for_stop(stop);
            SetupEnd::Stopped
        }
    }
}

/// Starts the sign-in of the fresh stand-in named by `index`.
fn fresh_sign_in(index: usize, stop: &LookStop) -> SetupEnd {
    let state = &FRESH[index];
    if state.load(Ordering::Acquire) & INSTALLED == 0 {
        return SetupEnd::NotStarted;
    }
    match sign_in_part(index) {
        Part::Works => {
            if !pause_until(stop, PART_WAIT) {
                return SetupEnd::Stopped;
            }
            state.store(INSTALLED | SIGNED_IN, Ordering::Release);
            SetupEnd::Done
        }
        Part::Fails => {
            if !pause_until(stop, PART_WAIT) {
                return SetupEnd::Stopped;
            }
            SetupEnd::Failed
        }
        Part::Waits => {
            wait_for_stop(stop);
            SetupEnd::Stopped
        }
    }
}
