//! The commands a person runs beside a machine: `copy` and `restore`.

#![allow(dead_code)]

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use rand::{RngExt, distr::Alphanumeric};
use sha2::{Digest, Sha256};

use crate::{machine, store::Stop};

/// Asks the running server for a copy and waits until it is in the store.
pub(crate) fn copy(settings_path: &Path) -> anyhow::Result<()> {
    let settings = machine::read(settings_path)?;
    if settings.service.is_none() {
        bail!("there is no copy store on this machine");
    }
    let socket = settings.state_dir.join(crate::backup::COPY_SOCKET);
    let mut stream = std::os::unix::net::UnixStream::connect(&socket)
        .with_context(|| "the Blank server is not running")?;
    stream
        .write_all(b"copy\n")
        .context("ask the Blank server for a copy")?;
    stream.flush().context("ask the Blank server for a copy")?;
    let mut line = String::new();
    let read = BufReader::new(stream)
        .read_line(&mut line)
        .context("read the answer from the Blank server")?;
    if read == 0 {
        bail!("the Blank server closed the connection without an answer");
    }
    let answer: serde_json::Value =
        serde_json::from_str(line.trim()).context("read the answer from the Blank server")?;
    if answer.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        Ok(())
    } else {
        let why = answer
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("the copy could not be made");
        bail!("{why}");
    }
}

/// How much room is kept free on the disk after a restore.
const RESTORE_ROOM: u64 = 2 * 1024 * 1024 * 1024;

/// Checks that `state_dir` is missing or empty and no server runs on it.
fn check_restore_destination(state_dir: &Path) -> anyhow::Result<()> {
    let lock = state_dir.join("blank.lock");
    if lock.is_file()
        && let Ok(file) = OpenOptions::new().read(true).write(true).open(&lock)
    {
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                bail!("the Blank server is running on this workspace");
            }
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(error).context("look at the workspace's lock");
            }
        }
    }
    match fs::metadata(state_dir) {
        Ok(meta) if meta.is_dir() => {
            let empty = fs::read_dir(state_dir)
                .context("look at the workspace folder")?
                .next()
                .is_none();
            if !empty {
                bail!("the workspace folder is not empty");
            }
        }
        Ok(_) => bail!("the workspace folder is not empty"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("look at the workspace folder"),
    }
    Ok(())
}

/// A downloaded copy beside the workspace folder that is removed when dropped.
struct TempDownload(PathBuf);

impl Drop for TempDownload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn temp_download(state_dir: &Path, tag: &str) -> anyhow::Result<TempDownload> {
    let parent = state_dir
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let suffix: String = rand::rng()
        .sample_iter(&Alphanumeric)
        .take(16)
        .map(char::from)
        .collect();
    let path = parent.join(format!(".blank-{tag}-{suffix}"));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&path)
        .with_context(|| "create a temporary file for the copy")?;
    Ok(TempDownload(path))
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Why downloading one copy did not finish.
enum DownloadError {
    Stopped,
    BadCopy,
    Network,
    Disk,
}

async fn wait_download(stop: &Stop, wait: Duration) -> Result<(), DownloadError> {
    tokio::select! {
        _ = stop.wait() => Err(DownloadError::Stopped),
        () = tokio::time::sleep(wait) => Ok(()),
    }
}
