//! Setting up Claude Code: running Anthropic's own installer and Claude Code's own sign-in.

use std::{
    fs::OpenOptions,
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use crate::{LookStop, SetupEnd};

/// The line Anthropic publishes to install Claude Code. Nothing from outside the code is
/// ever put into it.
const INSTALL_LINE: &str = "curl -fsSL https://claude.ai/install.sh | bash";

/// How long an AI's installer may take.
pub(crate) const INSTALL_WAIT: Duration = Duration::from_secs(15 * 60);

/// How long an AI's own sign-in may take.
pub(crate) const SIGN_IN_WAIT: Duration = Duration::from_secs(10 * 60);

/// How often a started program is checked for having ended.
const STEP: Duration = Duration::from_millis(10);

/// Installs Claude Code with Anthropic's own installer, or with `installer` when it is
/// given. Blocks.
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
    crate::programs::forget_found("claude");
    ended
}

/// Starts Claude Code's own sign-in in a new empty folder of its own, and removes that
/// folder when the run is over however it ended. Blocks.
pub(crate) fn sign_in(program: Option<&Path>, stop: &LookStop) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    let Some(path) = crate::claude::find_program(program) else {
        return SetupEnd::NotStarted;
    };
    let Some(folder) = new_run_folder("claude-sign-in") else {
        return SetupEnd::NotStarted;
    };
    let ended = run(
        &path,
        &["auth", "login"],
        Some(&folder),
        SIGN_IN_WAIT,
        stop,
        true,
    );
    let _ = std::fs::remove_dir_all(&folder);
    ended
}

/// Starts Claude Code's own sign-in for a person whose browser is on another computer,
/// and reads the page its program prints into `handback`. Removes its folder when the run
/// is over however it ended. Blocks.
pub fn sign_in_with_page(
    program: Option<&Path>,
    stop: &LookStop,
    handback: &crate::setup::page::Handback,
) -> SetupEnd {
    if stop.stopped() {
        handback.finish();
        return SetupEnd::Stopped;
    }
    let Some(path) = crate::claude::find_program(program) else {
        handback.finish();
        return SetupEnd::NotStarted;
    };
    let Some(folder) = new_run_folder("claude-sign-in") else {
        handback.finish();
        return SetupEnd::NotStarted;
    };
    let ended = run_page(
        &path,
        &["auth", "login"],
        &folder,
        SIGN_IN_WAIT,
        stop,
        handback,
    );
    handback.finish();
    let _ = std::fs::remove_dir_all(&folder);
    ended
}

/// Starts `program` with `args` in `folder` for an AI whose browser is on another computer.
/// Both outputs are read for sign-in links and dropped, and the program's input stays open
/// for a pasted code. Blocks until the program ends, the group is ended, `wait` is up, or
/// `stop` says to give up.
pub(crate) fn run_page(
    program: &Path,
    args: &[&str],
    folder: &Path,
    wait: Duration,
    stop: &LookStop,
    handback: &crate::setup::page::Handback,
) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    let machine = crate::programs::on_machine();
    let helper = folder.join("browser");
    let partial = folder.join("url.part");
    let link_file = folder.join("url");
    let page = folder.join("page");
    let token = if machine {
        let created = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&page)
            .and_then(|_| {
                std::fs::set_permissions(&page, std::fs::Permissions::from_mode(0o622))?;
                std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o1713))
            });
        if created.is_err() {
            return SetupEnd::NotStarted;
        }
        let token = format!(
            "{:032x}{:032x}",
            rand::random::<u128>(),
            rand::random::<u128>()
        );
        let script = format!(
            "#!/bin/sh\n{{\nprintf '%s\\n' \"$@\"\nprintf '%s\\n' '{}'\n}} > {}\n",
            token,
            shell_quote(&page)
        );
        if !crate::programs::write_private(&helper, script.as_bytes()) {
            return SetupEnd::NotStarted;
        }
        token
    } else {
        let script = format!(
            "#!/bin/sh\numask 077\nprintf '%s\\n' \"$@\" > {}\nmv {} {}\n",
            shell_quote(&partial),
            shell_quote(&partial),
            shell_quote(&link_file)
        );
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&helper)
            .and_then(|mut file| file.write_all(script.as_bytes()));
        if written.is_err() {
            return SetupEnd::NotStarted;
        }
        String::new()
    };
    let mut command = Command::new(program);
    command.args(args).current_dir(folder);
    for name in crate::claude::STRIPPED {
        command.env_remove(name);
    }
    command.env("BROWSER", &helper);
    crate::setup::add_program_folder(&mut command, program);
    let mut child = match crate::programs::start(
        command,
        crate::programs::Pipes {
            stdin: Stdio::piped(),
            stdout: Stdio::piped(),
            stderr: Stdio::piped(),
        },
    ) {
        Ok(child) => child,
        Err(_) => return SetupEnd::NotStarted,
    };
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin(), child.stdout(), child.stderr())
    else {
        child.end();
        return SetupEnd::NotStarted;
    };
    handback.input(stdin);
    reading_links(stdout, handback.clone());
    reading_links(stderr, handback.clone());
    let deadline = Instant::now() + wait;
    loop {
        if stop.stopped() {
            child.end();
            return SetupEnd::Stopped;
        }
        if machine {
            if let Ok(bytes) = std::fs::read(&page)
                && bytes.len() <= 64 * 1024
            {
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<&str> = text.lines().collect();
                if let Some((last, page_lines)) = lines.split_last()
                    && crate::programs::same_secret(last.as_bytes(), token.as_bytes())
                {
                    for line in page_lines {
                        handback.note_line(line);
                    }
                }
            }
        } else if let Ok(bytes) = std::fs::read(&link_file)
            && bytes.len() <= 64 * 1024
        {
            let text = String::from_utf8_lossy(&bytes);
            for line in text.lines() {
                handback.note_line(line);
            }
        }
        handback.maybe_publish();
        match child.try_wait() {
            Ok(Some(status)) => {
                child.end();
                return if status.success() {
                    SetupEnd::Done
                } else {
                    SetupEnd::Failed
                };
            }
            Ok(None) => {}
            Err(_) => {
                child.end();
                return SetupEnd::Failed;
            }
        }
        if Instant::now() >= deadline {
            child.end();
            return SetupEnd::TookTooLong;
        }
        std::thread::sleep(STEP);
    }
}

/// Reads `stream` line by line, handing every line to `handback` for sign-in links, and
/// throws the rest away. Very long lines are dropped.
fn reading_links(mut stream: impl Read + Send + 'static, handback: crate::setup::page::Handback) {
    const MOST_LINE: usize = 64 * 1024;
    drop(std::thread::spawn(move || {
        let mut line = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    for &byte in &chunk[..read] {
                        if byte == b'\n' {
                            if !line.is_empty() {
                                handback.note_line(&String::from_utf8_lossy(&line));
                                line.clear();
                            }
                        } else if line.len() < MOST_LINE {
                            line.push(byte);
                        } else {
                            line.clear();
                        }
                    }
                }
            }
        }
        if !line.is_empty() {
            handback.note_line(&String::from_utf8_lossy(&line));
        }
    }));
}

/// Makes a new empty folder named for `kind` under the system's folder for temporary files.
/// `None` when it cannot.
pub(crate) fn new_run_folder(kind: &str) -> Option<PathBuf> {
    let base = std::env::temp_dir();
    for _ in 0..16 {
        let folder = base.join(format!(
            "blank-{kind}-{}-{:016x}",
            std::process::id(),
            rand::random::<u64>()
        ));
        match std::fs::create_dir(&folder) {
            Ok(()) => return Some(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Starts `program` with `args` in `folder`, in a process group of its own, with Blank's
/// environment without the names in `STRIPPED`. Both outputs are read and thrown away. It
/// gets no input unless `keep_input_open` is true, and then an input pipe stays open with
/// nothing ever written to it. Blocks until the program ends, the group is ended, `wait` is
/// up, or `stop` says to give up.
pub(crate) fn run(
    program: &Path,
    args: &[&str],
    folder: Option<&Path>,
    wait: Duration,
    stop: &LookStop,
    keep_input_open: bool,
) -> SetupEnd {
    if stop.stopped() {
        return SetupEnd::Stopped;
    }
    let mut command = Command::new(program);
    command.args(args);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    for name in crate::claude::STRIPPED {
        command.env_remove(name);
    }
    crate::setup::add_program_folder(&mut command, program);
    let stdin = if keep_input_open {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = match crate::programs::start(
        command,
        crate::programs::Pipes {
            stdin,
            stdout: Stdio::piped(),
            stderr: Stdio::piped(),
        },
    ) {
        Ok(child) => child,
        Err(_) => return SetupEnd::NotStarted,
    };
    let held = if keep_input_open { child.stdin() } else { None };
    let stdout = child.stdout();
    let stderr = child.stderr();
    if (keep_input_open && held.is_none()) || stdout.is_none() || stderr.is_none() {
        child.end();
        return SetupEnd::NotStarted;
    }
    let _held = held;
    if let Some(stdout) = stdout {
        discard(stdout);
    }
    if let Some(stderr) = stderr {
        discard(stderr);
    }
    let deadline = Instant::now() + wait;
    loop {
        if stop.stopped() {
            child.end();
            return SetupEnd::Stopped;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                child.end();
                return if status.success() {
                    SetupEnd::Done
                } else {
                    SetupEnd::Failed
                };
            }
            Ok(None) => {}
            Err(_) => {
                child.end();
                return SetupEnd::Failed;
            }
        }
        if Instant::now() >= deadline {
            child.end();
            return SetupEnd::TookTooLong;
        }
        std::thread::sleep(STEP);
    }
}

/// Reads `stream` to its end and throws away what it says. The thread that reads is left to
/// end by itself when the stream closes, so nothing waits on it without an end.
fn discard(mut stream: impl Read + Send + 'static) {
    drop(std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }));
}

/// Quotes `path` as one shell argument.
fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_quoted_as_one_shell_argument() {
        assert_eq!(shell_quote(Path::new("/tmp/plain")), "'/tmp/plain'");
        assert_eq!(shell_quote(Path::new("/tmp/a'b c")), "'/tmp/a'\\''b c'");
    }
}
