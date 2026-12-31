//! The voice language chosen in Settings and the download of its speech pack.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

use blank_editors::fetch::FetchOutcome;
use blank_speech::packs::{normalize_code, pack_path};
use blank_speech::{pack_for, packs, read_language, write_language};

/// What the Voice part shows under the `Language` title.
#[derive(Clone, Debug, PartialEq)]
pub enum LanguageStanding {
    /// Nothing to say: the chosen language's pack is on this computer, or the microphone
    /// gets it when it is first pressed.
    Ready,
    /// The chosen language's pack is downloading, from 0 to 1.
    Getting { progress: f32 },
    /// The chosen language's pack did not download.
    Failed,
}

struct Download {
    id: u64,
    code: String,
    progress: Arc<Mutex<f32>>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Current {
    download: Option<Download>,
    failed: Option<String>,
}

fn state() -> &'static Mutex<Current> {
    static STATE: OnceLock<Mutex<Current>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Current::default()))
}

fn next_id() -> u64 {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    NEXT_ID.fetch_add(1, Ordering::Relaxed) + 1
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The folder that holds the chosen language and its speech packs.
fn folder() -> PathBuf {
    crate::store::voice_folder().unwrap_or_else(|| std::env::temp_dir().join("blank-voice"))
}

/// The language code chosen in Settings, English when none was chosen.
pub fn chosen() -> String {
    read_language(&folder()).to_string()
}

/// How the chosen language's pack stands on this computer.
pub fn standing() -> LanguageStanding {
    let code = chosen();
    let folder = folder();
    let Some(pack) = pack_for(&code) else {
        return LanguageStanding::Ready;
    };
    if pack_path(&folder, pack).is_some() {
        return LanguageStanding::Ready;
    }
    let current = lock(state());
    if let Some(download) = &current.download
        && download.code == code
    {
        let progress = *lock(&download.progress);
        return LanguageStanding::Getting { progress };
    }
    if current.failed.as_deref() == Some(code.as_str()) {
        return LanguageStanding::Failed;
    }
    LanguageStanding::Ready
}

/// Saves `code` as the chosen language and downloads its pack when it is missing.
pub fn choose(code: &str) {
    let code = normalize_code(code).unwrap_or("en");
    let folder = folder();
    if let Err(error) = write_language(&folder, code) {
        tracing::warn!(%error, "the voice language could not be saved");
    }
    let Some(pack) = pack_for(code) else {
        return;
    };
    if pack_path(&folder, pack).is_some() {
        let mut current = lock(state());
        if let Some(old) = current.download.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        current.failed = None;
        return;
    }
    start(code, pack, folder);
}

/// Tries the chosen language's download again after it failed.
pub fn retry() {
    let folder = folder();
    let code = read_language(&folder);
    let Some(pack) = pack_for(code) else {
        return;
    };
    if pack_path(&folder, pack).is_some() {
        let mut current = lock(state());
        if let Some(old) = current.download.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        current.failed = None;
        return;
    }
    start(code, pack, folder);
}

fn start(code: &'static str, pack: &'static blank_speech::Pack, folder: PathBuf) {
    let mut current = lock(state());
    if current
        .download
        .as_ref()
        .is_some_and(|old| old.code == code)
    {
        return;
    }
    if let Some(old) = current.download.take() {
        old.cancel.store(true, Ordering::Relaxed);
    }
    current.failed = None;
    let id = next_id();
    let progress = Arc::new(Mutex::new(0.0f32));
    let cancel = Arc::new(AtomicBool::new(false));
    current.download = Some(Download {
        id,
        code: code.to_string(),
        progress: progress.clone(),
        cancel: cancel.clone(),
    });
    drop(current);
    let spawned = thread::Builder::new()
        .name("blank-voice-pack".to_string())
        .spawn(move || {
            let mut report = |done: u64, total: u64| {
                let value = if total > 0 {
                    (done as f32 / total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                *lock(&progress) = value;
            };
            let outcome = packs::ensure_pack(&folder, pack, &mut report, &cancel);
            let mut current = lock(state());
            if current.download.as_ref().is_some_and(|old| old.id == id) {
                current.download = None;
                if let Err(error) = &outcome
                    && !matches!(error, FetchOutcome::Cancelled)
                {
                    tracing::warn!(?error, "the voice language pack did not download");
                    current.failed = Some(code.to_string());
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the voice language download did not start");
        let mut current = lock(state());
        if current.download.as_ref().is_some_and(|old| old.id == id) {
            current.download = None;
            current.failed = Some(code.to_string());
        }
    }
}
