#![allow(dead_code)]
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::shared::Shared;

const UPDATE_WAIT: Duration = Duration::from_secs(10 * 60);
const STEP: Duration = Duration::from_millis(50);
const FOLDERS: [&str; 10] = [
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
];

#[derive(Clone)]
pub(crate) struct Place {
    home: PathBuf,
    work: PathBuf,
}

pub(crate) fn place(ai_user: Option<&str>) -> Option<Place> {
    let work = blank_agent::ai_folder();
    let home = match (&work, ai_user) {
        (Some(folder), _) => folder.parent().map(Path::to_path_buf),
        (None, None) => std::env::var_os("HOME").map(PathBuf::from),
        (None, Some(user)) => Some(PathBuf::from(format!("/home/{user}"))),
    }?;
    Some(Place {
        work: work.unwrap_or_else(|| home.clone()),
        home,
    })
}

fn env_or(name: &str, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn path_env(home: &Path) -> String {
    let mut folders: Vec<String> = FOLDERS
        .iter()
        .map(|folder| home.join(folder).to_string_lossy().into_owned())
        .collect();
    folders.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(str::to_string));
    folders.join(":")
}

fn stop(child: &mut Child, pid: i32) {
    #[cfg(unix)]
    {
        let _ = Command::new("/bin/kill")
            .args(["-TERM", "--", &format!("-{pid}")])
            .status();
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(STEP);
        }
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub(crate) fn update(
    shared: &Arc<Shared>,
    place: &Place,
    ai_user: Option<&str>,
    program: &str,
) -> bool {
    let mut command = if let Some(user) = ai_user {
        let mut command = Command::new("sudo");
        command.args(["-n", "-H", "-u", user, "--", "/usr/bin/env", "-i", "-C"]);
        command
    } else {
        let mut command = Command::new("/usr/bin/env");
        command.args(["-i", "-C"]);
        command
    };
    command
        .arg(&place.work)
        .arg(format!("HOME={}", place.home.display()))
        .arg(format!("PATH={}", path_env(&place.home)))
        .arg(format!("LANG={}", env_or("LANG", "C.UTF-8")))
        .arg(format!("TZ={}", env_or("TZ", "UTC")))
        .arg(program)
        .arg("update")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let pid = child.id() as i32;
    let deadline = Instant::now() + UPDATE_WAIT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        if Instant::now() >= deadline || shared.database().is_none() {
            stop(&mut child, pid);
            return false;
        }
        std::thread::sleep(STEP);
    }
}
