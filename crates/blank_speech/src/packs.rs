//! The language packs TinyASR reads, where they come from, and which pack serves each language.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use blank_editors::fetch::{DownloadRequest, FetchOutcome, HostRule, download_file};
use flate2::read::GzDecoder;
use reqwest::Url;
use serde::Deserialize;

/// Where published language packs are kept.
const BASE_URL: &str = "https://github.com/runblank/blank/releases/download/voice/";

/// A developer's replacement folder for language packs.
const BASE_URL_ENV: &str = "BLANK_VOICE_URL";

/// The largest language pack download Blank will accept, in bytes (128 MiB).
const MAX_PACK_BYTES: u64 = 128 * 1024 * 1024;

/// One language a pack recognizes.
#[derive(Clone, Debug, Deserialize)]
pub struct Language {
    pub code: String,
    pub name: String,
}

/// One downloadable speech recognition model and the languages it holds.
#[derive(Clone, Debug, Deserialize)]
pub struct Pack {
    pub file: String,
    pub size: u64,
    pub sha256: String,
    pub languages: Vec<Language>,
}

#[derive(Deserialize)]
struct PackList {
    packs: Vec<Pack>,
}

/// Every published pack, in the order of `packs.json`.
pub fn packs() -> &'static [Pack] {
    static PACKS: OnceLock<Vec<Pack>> = OnceLock::new();
    PACKS.get_or_init(|| {
        let list: PackList = serde_json::from_str(include_str!("../packs.json"))
            .expect("packs.json is not a valid pack list");
        list.packs
    })
}

/// The code the pack list knows for `code`, ignoring case and region.
pub fn normalize_code(code: &str) -> Option<&'static str> {
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    for pack in packs() {
        for lang in &pack.languages {
            if lang.code.eq_ignore_ascii_case(code) {
                return Some(&lang.code);
            }
        }
    }
    let base = |s: &str| s.split(['-', '_']).next().unwrap_or(s).to_ascii_lowercase();
    let wanted = base(code);
    let aliases = [("nb", "no"), ("nn", "no"), ("zh", "zh")];
    let wanted = aliases
        .iter()
        .find(|(alias, _)| *alias == wanted)
        .map_or(wanted, |(_, to)| (*to).to_string());
    for pack in packs() {
        for lang in &pack.languages {
            if base(&lang.code) == wanted {
                return Some(&lang.code);
            }
        }
    }
    None
}

/// The name of the file in the voice folder that keeps the chosen language.
pub const LANGUAGE_FILE: &str = "language";

/// The language code kept in `folder`. With no file, an empty file, or a word the pack
/// list does not know, the language is English.
pub fn read_language(folder: &Path) -> &'static str {
    let Ok(text) = fs::read_to_string(folder.join(LANGUAGE_FILE)) else {
        return "en";
    };
    normalize_code(&text).unwrap_or("en")
}

/// Keeps `code` as the chosen language in `folder`. Makes the folder when it is not there yet.
pub fn write_language(folder: &Path, code: &str) -> std::io::Result<()> {
    let code = normalize_code(code).unwrap_or("en");
    fs::create_dir_all(folder)?;
    fs::write(folder.join(LANGUAGE_FILE), format!("{code}\n"))
}

/// The English name of a language code.
pub fn language_name(code: &str) -> Option<&'static str> {
    let code = normalize_code(code)?;
    packs()
        .iter()
        .flat_map(|pack| &pack.languages)
        .find(|lang| lang.code == code)
        .map(|lang| lang.name.as_str())
}

/// The pack that recognizes `code`: its own single-language pack when there is one.
pub fn pack_for(code: &str) -> Option<&'static Pack> {
    let code = normalize_code(code)?;
    let own = format!("{code}.tzf.gz");
    if let Some(pack) = packs().iter().find(|pack| pack.file == own) {
        return Some(pack);
    }
    let shared = match code {
        "en" => Some("en-ru-uk.tzf.gz"),
        "es" | "it" | "pt" => Some("en-es-it-pt.tzf.gz"),
        "fr" | "de" => Some("fr-de.tzf.gz"),
        "km" => Some("en-km.tzf.gz"),
        _ => None,
    };
    if let Some(file) = shared
        && let Some(pack) = packs().iter().find(|pack| pack.file == file)
    {
        return Some(pack);
    }
    packs()
        .iter()
        .find(|pack| pack.languages.iter().any(|lang| lang.code == code))
}

/// Every language code in the pack list, once each, for the language finder.
pub fn all_codes() -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = Vec::new();
    for pack in packs() {
        for lang in &pack.languages {
            let code = lang.code.as_str();
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    codes
}

/// Where an unpacked pack lives inside `folder`.
pub fn unpacked_path(folder: &Path, pack: &Pack) -> PathBuf {
    let name = pack.file.strip_suffix(".gz").unwrap_or(&pack.file);
    folder.join(name)
}

/// The folder of packs that came with the program, if the program sits where one is expected.
fn bundled_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if cfg!(target_os = "macos") {
        Some(dir.join("../Resources/voice"))
    } else if cfg!(target_os = "linux") {
        Some(dir.join("../share/blank/voice"))
    } else if cfg!(target_os = "windows") {
        Some(dir.join("voice"))
    } else {
        None
    }
}

/// Where `pack` is already unpacked: first in the folder that came with the program, then in the person's own folder.
pub fn pack_path(folder: &Path, pack: &Pack) -> Option<PathBuf> {
    if let Some(dir) = bundled_dir() {
        let path = unpacked_path(&dir, pack);
        if path.is_file() {
            return Some(path);
        }
    }
    let path = unpacked_path(folder, pack);
    path.is_file().then_some(path)
}

/// The folder and host rule packs are fetched from.
fn base() -> Option<(Url, HostRule)> {
    let override_url = std::env::var(BASE_URL_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty());
    let overridden = override_url.is_some();
    let text = override_url.unwrap_or_else(|| BASE_URL.to_string());
    let mut text = text.trim().trim_end_matches('/').to_string();
    text.push('/');
    let url = Url::parse(&text).ok()?;
    let host = url.host_str()?;
    let local = overridden && url.scheme() == "http" && matches!(host, "127.0.0.1" | "localhost");
    if url.scheme() != "https" && !local {
        return None;
    }
    let rule = HostRule::for_list(&url, overridden);
    Some((url, rule))
}

/// The address a pack is downloaded from.
pub fn pack_url(pack: &Pack) -> Option<String> {
    let (base, _) = base()?;
    base.join(&pack.file).ok().map(|url| url.to_string())
}

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// One download of a pack that other callers for the same pack can wait on.
struct PackDownload {
    state: Mutex<DownloadState>,
    wake: Condvar,
}

struct DownloadState {
    done: u64,
    total: u64,
    outcome: Option<Result<(), FetchOutcome>>,
}

/// The downloads under way, by the unpacked file each one writes.
fn downloads() -> &'static Mutex<HashMap<PathBuf, Arc<PackDownload>>> {
    static DOWNLOADS: OnceLock<Mutex<HashMap<PathBuf, Arc<PackDownload>>>> = OnceLock::new();
    DOWNLOADS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Make sure `pack` is unpacked in `folder`, downloading it if needed.
///
/// Only one download per pack runs at a time; another caller waits for it and then finds
/// the unpacked file, stopping at once if its own `cancel` is set. A failed or cancelled
/// attempt leaves nothing behind. `progress` receives bytes done and bytes in all.
pub fn ensure_pack(
    folder: &Path,
    pack: &Pack,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<PathBuf, FetchOutcome> {
    if let Some(path) = pack_path(folder, pack) {
        return Ok(path);
    }
    let final_path = unpacked_path(folder, pack);
    'wait: loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(FetchOutcome::Cancelled);
        }
        if let Some(path) = pack_path(folder, pack) {
            return Ok(path);
        }
        let (slot, owner) = {
            let mut under_way = lock(downloads());
            match under_way.get(&final_path) {
                Some(slot) => (slot.clone(), false),
                None => {
                    let slot = Arc::new(PackDownload {
                        state: Mutex::new(DownloadState {
                            done: 0,
                            total: pack.size,
                            outcome: None,
                        }),
                        wake: Condvar::new(),
                    });
                    under_way.insert(final_path.clone(), slot.clone());
                    (slot, true)
                }
            }
        };
        if owner {
            let result = download_pack(folder, pack, &final_path, &slot, cancel, progress);
            {
                let mut state = lock(&slot.state);
                state.outcome = Some(result.clone());
                slot.wake.notify_all();
            }
            {
                let mut under_way = lock(downloads());
                if under_way
                    .get(&final_path)
                    .is_some_and(|held| Arc::ptr_eq(held, &slot))
                {
                    under_way.remove(&final_path);
                }
            }
            return result.map(|()| final_path);
        }
        let mut state = lock(&slot.state);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(FetchOutcome::Cancelled);
            }
            if let Some(outcome) = state.outcome.clone() {
                match outcome {
                    Ok(()) => return Ok(final_path),
                    Err(FetchOutcome::Cancelled) => continue 'wait,
                    Err(other) => return Err(other),
                }
            }
            progress(state.done, state.total);
            let (next, _) = slot
                .wake
                .wait_timeout(state, Duration::from_millis(20))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next;
        }
    }
}

fn download_pack(
    folder: &Path,
    pack: &Pack,
    final_path: &Path,
    slot: &PackDownload,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), FetchOutcome> {
    if cancel.load(Ordering::Relaxed) {
        return Err(FetchOutcome::Cancelled);
    }
    let Some((base, rule)) = base() else {
        return Err(FetchOutcome::NoConnection);
    };
    let url = base
        .join(&pack.file)
        .map_err(|_| FetchOutcome::NoConnection)?;
    if fs::create_dir_all(folder).is_err() {
        return Err(FetchOutcome::WriteFailed);
    }
    let gz_path = folder.join(&pack.file);
    let request = DownloadRequest {
        url: url.as_str(),
        path: &gz_path,
        size: pack.size,
        sha256: &pack.sha256,
        limit: MAX_PACK_BYTES,
    };
    let mut report = |done: u64, total: u64| {
        {
            let mut state = lock(&slot.state);
            state.done = done;
            state.total = total;
        }
        slot.wake.notify_all();
        progress(done, total);
    };
    if let Err(outcome) = download_file(&rule, &request, &mut report, cancel) {
        let _ = fs::remove_file(&gz_path);
        return Err(outcome);
    }
    let result = unpack(&gz_path, final_path, cancel);
    let _ = fs::remove_file(&gz_path);
    result
}

fn unpack(gz_path: &Path, final_path: &Path, cancel: &AtomicBool) -> Result<(), FetchOutcome> {
    let folder = final_path.parent().unwrap_or_else(|| Path::new("."));
    let temp_path = folder.join(format!(
        ".{}.{}.tmp",
        final_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("pack"),
        std::process::id()
    ));
    let temp = Temp(temp_path.clone());
    let mut decoder = GzDecoder::new(File::open(gz_path).map_err(|_| FetchOutcome::WriteFailed)?);
    let mut out = File::create(&temp_path).map_err(|_| FetchOutcome::WriteFailed)?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(FetchOutcome::Cancelled);
        }
        let count = match decoder.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(_) => return Err(FetchOutcome::BrokenOff),
        };
        out.write_all(&buffer[..count])
            .map_err(|_| FetchOutcome::WriteFailed)?;
    }
    drop(out);
    if cancel.load(Ordering::Relaxed) {
        return Err(FetchOutcome::Cancelled);
    }
    fs::rename(&temp_path, final_path).map_err(|_| FetchOutcome::WriteFailed)?;
    std::mem::forget(temp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn the_language_file_falls_back_to_english() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "blank_speech_language_{}_{nanos}",
            std::process::id()
        ));
        let no_file = root.join("no-file");
        assert_eq!(read_language(&no_file), "en");

        let unknown = root.join("unknown");
        fs::create_dir_all(&unknown).unwrap();
        fs::write(unknown.join(LANGUAGE_FILE), "Klingon\n").unwrap();
        assert_eq!(read_language(&unknown), "en");

        let tamil = root.join("tamil");
        write_language(&tamil, "ta").unwrap();
        assert_eq!(read_language(&tamil), "ta");
        let _ = fs::remove_dir_all(&root);
    }
}
