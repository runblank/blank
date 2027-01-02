//! The commands a person runs beside a machine: `copy` and `restore`.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use blank_db::{CopyError, CopyStop, CopyUse, restore_copy};
use rand::{RngExt, distr::Alphanumeric};
use sha2::{Digest, Sha256};

use crate::{
    machine,
    store::{CopyInfo, Stop, Store, StoreError, again, allowed_address, pause},
};

/// Asks the running server for a copy and waits until it is in the store.
pub(crate) fn copy(settings_path: &Path) -> anyhow::Result<()> {
    let settings = machine::read(settings_path)?;
    if settings.service.is_none() {
        bail!("there is no copy store on this machine");
    }
    ask_for_copy(&settings.state_dir.join(crate::backup::COPY_SOCKET))
}

/// Asks the server listening at `socket` for a copy.
#[cfg(unix)]
fn ask_for_copy(socket: &Path) -> anyhow::Result<()> {
    use std::io::{BufRead, BufReader};

    let mut stream = std::os::unix::net::UnixStream::connect(socket)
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

/// A machine is a Linux computer: no server listens for this anywhere else.
#[cfg(not(unix))]
fn ask_for_copy(_socket: &Path) -> anyhow::Result<()> {
    bail!("only a Linux machine makes copies");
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

/// Downloads one copy into `path`, going on where a broken download stopped. A file that
/// does not match the length or hash twice is a bad copy.
async fn download_copy(
    client: &reqwest::Client,
    url: &str,
    path: &Path,
    expected_bytes: u64,
    expected_sha: &str,
    stop: &Stop,
) -> Result<(), DownloadError> {
    if !allowed_address(url) {
        return Err(DownloadError::Network);
    }
    for checksum_try in 0..2 {
        OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(path)
            .map_err(|_| DownloadError::Disk)?;
        let mut stalled = 0u32;
        loop {
            if stop.is_stopped() {
                return Err(DownloadError::Stopped);
            }
            let mut offset = fs::metadata(path).map_err(|_| DownloadError::Disk)?.len();
            if offset > expected_bytes {
                return Err(DownloadError::BadCopy);
            }
            if offset == expected_bytes {
                break;
            }
            let mut request = client.get(url);
            if offset > 0 {
                request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
            }
            let sent = tokio::select! {
                _ = stop.wait() => return Err(DownloadError::Stopped),
                result = request.send() => result,
            };
            let mut response = match sent {
                Ok(response) => response,
                Err(_) => {
                    stalled += 1;
                    if stalled >= 10 {
                        return Err(DownloadError::Network);
                    }
                    wait_download(stop, Duration::from_millis(100)).await?;
                    continue;
                }
            };
            let status = response.status().as_u16();
            if status == 416 && offset == expected_bytes {
                break;
            }
            if status == 416 {
                return Err(DownloadError::BadCopy);
            }
            if !(200..300).contains(&status) {
                stalled += 1;
                if stalled >= 10 {
                    return Err(DownloadError::Network);
                }
                wait_download(stop, Duration::from_millis(100)).await?;
                continue;
            }
            if status == 200 && offset > 0 {
                OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .open(path)
                    .map_err(|_| DownloadError::Disk)?;
                offset = 0;
                stalled += 1;
                if stalled >= 10 {
                    return Err(DownloadError::Network);
                }
            }
            let mut file = OpenOptions::new()
                .append(true)
                .open(path)
                .map_err(|_| DownloadError::Disk)?;
            let mut current = offset;
            let mut failed_midway = false;
            loop {
                let chunk = tokio::select! {
                    _ = stop.wait() => return Err(DownloadError::Stopped),
                    chunk = response.chunk() => chunk,
                };
                match chunk {
                    Ok(Some(bytes)) => {
                        if current.saturating_add(bytes.len() as u64) > expected_bytes {
                            return Err(DownloadError::BadCopy);
                        }
                        file.write_all(&bytes).map_err(|_| DownloadError::Disk)?;
                        current += bytes.len() as u64;
                    }
                    Ok(None) => break,
                    Err(_) => {
                        failed_midway = true;
                        break;
                    }
                }
            }
            drop(file);
            if current > offset {
                stalled = 0;
            } else if failed_midway {
                stalled += 1;
                if stalled >= 10 {
                    return Err(DownloadError::Network);
                }
                wait_download(stop, Duration::from_millis(100)).await?;
            } else {
                stalled += 1;
                if stalled >= 10 {
                    return Err(DownloadError::Network);
                }
            }
        }
        let sha = sha256_of(path).map_err(|_| DownloadError::Disk)?;
        if sha == expected_sha {
            return Ok(());
        }
        if checksum_try == 1 {
            return Err(DownloadError::BadCopy);
        }
    }
    Err(DownloadError::BadCopy)
}

/// How many bytes are free on the disk at `path`.
fn free_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let stat = rustix::fs::statvfs(path).ok()?;
        Some(stat.f_bavail.saturating_mul(stat.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Asks the service for the copies, trying a few times when it does not answer.
async fn list_retrying(store: &Store, stop: &Stop) -> anyhow::Result<Vec<CopyInfo>> {
    let mut last = StoreError::Unreachable;
    for attempt in 0..4u32 {
        match store.list(stop).await {
            Ok(copies) => return Ok(copies),
            Err(StoreError::Stopped) => bail!("the restore was stopped"),
            Err(error @ StoreError::TimedOut) => bail!("{error}"),
            Err(error) => {
                last = error;
                if attempt < 3 && again(error) {
                    pause(stop, Duration::from_millis(200 << (attempt + 1)))
                        .await
                        .map_err(|error| anyhow::anyhow!("{error}"))?;
                } else {
                    break;
                }
            }
        }
    }
    bail!("{last}")
}

/// Brings the newest whole copy back into a workspace folder that is empty or missing.
pub(crate) fn restore(settings_path: &Path) -> anyhow::Result<()> {
    let settings = machine::read(settings_path)?;
    check_restore_destination(&settings.state_dir)?;
    let Some(service) = settings.service.clone() else {
        return Ok(());
    };
    let store = Store::new(service.address, service.secret_file);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .context("start the restore")?;
    runtime.block_on(restore_work(&settings, &store))
}

/// Runs a restore until it ends or the command is told to stop.
async fn restore_work(settings: &machine::Settings, store: &Store) -> anyhow::Result<()> {
    let stop = Stop::new();
    let copy_stop = CopyStop::new();
    let watcher = {
        let stop = stop.clone();
        let copy_stop = copy_stop.clone();
        tokio::spawn(async move {
            stop.wait().await;
            copy_stop.stop();
        })
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("make the download client")?;
    let work = restore_loop(settings, store, &stop, &copy_stop, &client);
    tokio::pin!(work);
    let result = tokio::select! {
        result = &mut work => result,
        _ = crate::boot::stopped() => {
            stop.stop();
            (&mut work).await
        }
    };
    watcher.abort();
    result
}

async fn restore_loop(
    settings: &machine::Settings,
    store: &Store,
    stop: &Stop,
    copy_stop: &CopyStop,
    client: &reqwest::Client,
) -> anyhow::Result<()> {
    let copies = list_retrying(store, stop).await?;
    if copies.is_empty() {
        return Ok(());
    }
    let mut newest = true;
    for copy in &copies {
        if stop.is_stopped() {
            bail!("the restore was stopped");
        }
        match restore_candidate(settings, store, &copy.copy, stop, copy_stop, client).await {
            Ok(true) => return Ok(()),
            Ok(false) => {
                if newest {
                    eprintln!("the newest copy is not whole; taking the one before it");
                } else {
                    eprintln!("a copy is not whole; taking the one before it");
                }
                newest = false;
            }
            Err(error) => return Err(error),
        }
    }
    bail!("there is no whole copy to bring back");
}

/// Downloads and brings back one copy. `Ok(false)` when the copy itself is bad.
async fn restore_candidate(
    settings: &machine::Settings,
    store: &Store,
    copy: &str,
    stop: &Stop,
    copy_stop: &CopyStop,
    client: &reqwest::Client,
) -> anyhow::Result<bool> {
    let link = link_retrying(store, stop, copy).await?;
    let download = temp_download(&settings.state_dir, "restore-download")?;
    match download_copy(
        client,
        &link.url,
        &download.0,
        link.bytes,
        &link.sha256,
        stop,
    )
    .await
    {
        Ok(()) => {}
        Err(DownloadError::Stopped) => bail!("the restore was stopped"),
        Err(DownloadError::BadCopy) => return Ok(false),
        Err(DownloadError::Network) => bail!("the copy could not be downloaded"),
        Err(DownloadError::Disk) => bail!("the copy could not be written to the disk"),
    }
    let free_path = if settings.state_dir.exists() {
        settings.state_dir.clone()
    } else {
        settings
            .state_dir
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    let free = free_bytes(&free_path).unwrap_or(u64::MAX);
    let max_bytes = free.saturating_sub(RESTORE_ROOM);
    let mut last_error = None;
    for attempt in 0..3u32 {
        if stop.is_stopped() {
            bail!("the restore was stopped");
        }
        let path = download.0.clone();
        let state = settings.state_dir.clone();
        let install = settings.install_dir.clone();
        let stop_copy = copy_stop.clone();
        let restored = tokio::task::spawn_blocking(move || {
            restore_copy(
                &path,
                &state,
                &install,
                max_bytes,
                &stop_copy,
                CopyUse::Backup,
                |_| {},
            )
        })
        .await
        .map_err(|_| anyhow::anyhow!("the restore thread stopped"))?;
        match restored {
            Ok(_) => return Ok(true),
            Err(error) => {
                if stop.is_stopped() {
                    bail!("the restore was stopped");
                }
                match error {
                    CopyError::BadCopy(_) | CopyError::Mismatch(_) | CopyError::UnsafeEntry(_) => {
                        return Ok(false);
                    }
                    CopyError::Stopped => bail!("the restore was stopped"),
                    other => {
                        last_error = Some(other.to_string());
                        if attempt < 2 {
                            tokio::select! {
                                _ = stop.wait() => bail!("the restore was stopped"),
                                () = tokio::time::sleep(Duration::from_millis(100)) => {}
                            }
                        }
                    }
                }
            }
        }
    }
    Err(anyhow::anyhow!(last_error.unwrap_or_else(|| {
        "the copy could not be brought back".to_string()
    })))
}

/// Asks where to download one copy, trying a few times when the service does not answer.
async fn link_retrying(
    store: &Store,
    stop: &Stop,
    copy: &str,
) -> anyhow::Result<crate::store::DownloadLink> {
    let mut last = StoreError::Unreachable;
    for attempt in 0..4u32 {
        match store.download_link(stop, copy).await {
            Ok(link) => return Ok(link),
            Err(StoreError::Stopped) => bail!("the restore was stopped"),
            Err(error @ StoreError::TimedOut) => bail!("{error}"),
            Err(error) => {
                last = error;
                if attempt < 3 && again(error) {
                    pause(stop, Duration::from_millis(200 << (attempt + 1)))
                        .await
                        .map_err(|error| anyhow::anyhow!("{error}"))?;
                } else {
                    break;
                }
            }
        }
    }
    bail!("{last}")
}
