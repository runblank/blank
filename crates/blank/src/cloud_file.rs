//! The copies of a business's files that Cloud keeps on this computer.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use blank_client::web::{Fetch, Fetched, Machine, Method, SendFile, Stop, Timeouts, WebError};
use blank_core::file_field::file_parts;
use blank_core::{Json, JsonMap, SheetRef, parse_json};
use sha2::{Digest as _, Sha256};
use std::time::Instant;

/// The folder under the computer's state folder that holds Cloud copies.
const CLOUD_FILES: &str = "cloud-files";

/// The beginning of the sidecar file that says which version a copy is and whether it has
/// changes the machine does not have yet.
const META_PREFIX: &str = ".blankmeta.";

/// Keeps temporary sidecar names apart within one process.
static META_SERIAL: AtomicU64 = AtomicU64::new(0);

/// What stands beside a copy: the version it came from, whether it has changes the machine
/// does not have yet, when it was last opened, and which row shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// The version the machine last gave this copy.
    pub version: Option<String>,
    /// Whether the copy has changes the machine does not have yet.
    pub unsent: bool,
    /// When the copy was last opened, in seconds since 1970.
    pub opened: u64,
    /// The row whose file field shows this copy.
    pub at: Option<SheetRef>,
    /// The stored value this copy belongs to.
    pub value: Option<String>,
}

/// The folder all Cloud copies live in.
pub fn root(state_folder: &Path) -> PathBuf {
    state_folder.join(CLOUD_FILES)
}

/// The folder one workspace's copies live in.
pub fn workspace_folder(root: &Path, workspace: &str) -> PathBuf {
    root.join(workspace)
}

/// The path of the copy of the file `value` names, inside the workspace's copy folder.
pub fn copy_path(folder: &Path, value: &str) -> Option<PathBuf> {
    let parts = file_parts(value)?;
    let mut path = folder.to_path_buf();
    for part in parts {
        path.push(disk_name(part));
    }
    Some(path)
}

/// The name a part of a stored value takes on the disk. What Windows does not take is
/// escaped the same way on every system, and no two different parts get the same name.
pub fn disk_name(part: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = part.chars().collect();
    let reserved = reserved_windows_name(part);
    for (index, ch) in chars.iter().copied().enumerate() {
        let trailing = matches!(ch, '.' | ' ')
            && chars[index + 1..]
                .iter()
                .all(|next| matches!(*next, '.' | ' '));
        let bad = matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '%')
            || (ch as u32) < 0x20
            || ch == '\u{7f}'
            || trailing
            || (index == 0 && reserved);
        if bad {
            let mut bytes = [0u8; 4];
            for byte in ch.encode_utf8(&mut bytes).as_bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        return "%".to_string();
    }
    if out.len() > 240 {
        let mut cut = 0;
        for (index, ch) in out.char_indices() {
            let next = index + ch.len_utf8();
            if next > 190 {
                break;
            }
            cut = next;
        }
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.truncate(cut);
        out.push_str(&format!("%T{hash:016x}"));
    }
    out
}

/// Whether `part` names a device Windows reserves.
fn reserved_windows_name(part: &str) -> bool {
    let trimmed = part.trim_end_matches([' ', '.']);
    let base = trimmed.split('.').next().unwrap_or(trimmed);
    let upper = base.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'))
}

/// The sidecar that stands beside the copy at `data`.
pub fn meta_path(data: &Path) -> PathBuf {
    let parent = data.parent().unwrap_or_else(|| Path::new("."));
    let name = data
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    parent.join(format!("{META_PREFIX}{name}"))
}

/// Makes `path` and each missing folder above it private. A folder that is already there
/// is left as it is.
pub fn make_private(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty() || path.is_dir() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        make_private(parent)?;
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

/// Reads the sidecar beside the copy at `data`. A sidecar that exists but cannot be read
/// counts as changes that never reached the machine, so nothing deletes them.
pub fn read_meta(data: &Path) -> Meta {
    let text = match fs::read_to_string(meta_path(data)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Meta::default(),
        Err(_) => return Meta::default_unsent(),
    };
    let Some(json) = parse_json(&text) else {
        return Meta::default_unsent();
    };
    if !json.is_object() {
        return Meta::default_unsent();
    }
    let field = |name: &str| json.get(name);
    Meta {
        version: field("version").and_then(Json::as_str).map(str::to_string),
        unsent: field("unsent").and_then(Json::as_bool).unwrap_or(false),
        opened: field("opened").and_then(Json::as_u64).unwrap_or(0),
        at: field("sheet")
            .and_then(Json::as_str)
            .zip(field("key").and_then(Json::as_str))
            .map(|(kind, key)| SheetRef {
                kind: kind.to_string(),
                key: key.to_string(),
            }),
        value: field("value").and_then(Json::as_str).map(str::to_string),
    }
}

impl Meta {
    /// What a sidecar that exists but cannot be read stands for.
    fn default_unsent() -> Meta {
        Meta {
            unsent: true,
            ..Meta::default()
        }
    }
}

/// Writes the sidecar beside the copy at `data`.
pub fn write_meta(data: &Path, meta: &Meta) -> io::Result<()> {
    let parent = data.parent().unwrap_or_else(|| Path::new("."));
    make_private(parent)?;
    let mut map = JsonMap::new();
    map.insert(
        "version".to_string(),
        meta.version
            .as_ref()
            .map(|version| Json::String(version.clone()))
            .unwrap_or(Json::Null),
    );
    map.insert("unsent".to_string(), Json::Bool(meta.unsent));
    map.insert("opened".to_string(), Json::Number(meta.opened.into()));
    if let Some(at) = &meta.at {
        map.insert("sheet".to_string(), Json::String(at.kind.clone()));
        map.insert("key".to_string(), Json::String(at.key.clone()));
    }
    if let Some(value) = &meta.value {
        map.insert("value".to_string(), Json::String(value.clone()));
    }
    let text = Json::Object(map).to_string();
    let target = meta_path(data);
    let serial = META_SERIAL.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(
        "{META_PREFIX}{}.{}.tmp",
        std::process::id(),
        serial
    ));
    fs::write(&temp, text)?;
    match fs::rename(&temp, &target) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

/// The computer's Downloads folder.
pub fn downloads_folder() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(target_os = "windows"))]
    let home = std::env::var_os("HOME");
    home.filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join("Downloads"))
}

/// A file's name with ` (your version)` before its ending.
pub fn name_with_yours(name: &str) -> String {
    if let Some((stem, ending)) = name.rsplit_once('.')
        && !stem.is_empty()
        && !ending.is_empty()
    {
        return format!("{stem} (your version).{ending}");
    }
    format!("{name} (your version)")
}

/// A name's next form with `n` before its ending.
fn numbered(name: &str, n: u64) -> String {
    if let Some((stem, ending)) = name.rsplit_once('.')
        && !stem.is_empty()
        && !ending.is_empty()
    {
        return format!("{stem} {n}.{ending}");
    }
    format!("{name} {n}")
}

/// Copies `source` into Downloads under `name`, taking the next free name when that one is
/// taken. Writes into a file made anew, so two at once never share a name.
pub fn put_in_downloads(source: &Path, name: &str) -> io::Result<PathBuf> {
    let folder = downloads_folder().ok_or_else(|| io::Error::other("no Downloads folder"))?;
    fs::create_dir_all(&folder)?;
    let mut input = fs::File::open(source)?;
    for n in 1..100_000u64 {
        let candidate = if n == 1 {
            name.to_string()
        } else {
            numbered(name, n)
        };
        let target = folder.join(&candidate);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        let mut output = match options.open(&target) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let copied = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
        if let Err(error) = copied {
            let _ = fs::remove_file(&target);
            return Err(error);
        }
        return Ok(target);
    }
    Err(io::Error::other("no free name in Downloads"))
}

/// Puts the copy at `source` into Downloads with ` (your version)` before its ending.
pub fn save_yours(source: &Path, name: &str) -> io::Result<PathBuf> {
    put_in_downloads(source, &name_with_yours(name))
}

/// Copies not opened for this long go.
const OLD_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The most all copies of a machine may take before the oldest unused ones go.
const MOST_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Seconds since 1970 now.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// One copy on disk that cleanup looks at.
struct Staged {
    data: PathBuf,
    meta: Meta,
    size: u64,
}

/// Walks `folder` and collects the copies on disk and their sidecars.
fn staged_copies(folder: &Path, out: &mut Vec<Staged>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(META_PREFIX) || name.ends_with(".blankpart") {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            staged_copies(&path, out);
        } else if kind.is_file() {
            let meta = read_meta(&path);
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            out.push(Staged {
                data: path,
                meta,
                size,
            });
        }
    }
}

/// Removes leftover `.blankpart` files older than a day.
fn remove_old_parts(folder: &Path, now: u64) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            remove_old_parts(&path, now);
            continue;
        }
        if !name.ends_with(".blankpart") {
            continue;
        }
        let age = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|since| now.saturating_sub(since.as_secs()))
            .unwrap_or(0);
        if age >= 24 * 60 * 60 {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Removes a copy, its sidecar and the empty folder it stood in, stopping at `folder`.
fn remove_copy(data: &Path, folder: &Path) {
    let _ = fs::remove_file(data);
    let _ = fs::remove_file(meta_path(data));
    let mut at = data.parent();
    while let Some(parent) = at {
        if parent == folder || parent.as_os_str().is_empty() || fs::remove_dir(parent).is_err() {
            break;
        }
        at = parent.parent();
    }
}

/// Removes copies not opened for thirty days, then the oldest ones while all are over two
/// gigabytes. Copies with changes the machine does not have yet never go.
pub fn cleanup(folder: &Path) {
    let mut copies = Vec::new();
    staged_copies(folder, &mut copies);
    let now = now_secs();
    remove_old_parts(folder, now);
    let mut left = Vec::new();
    for copy in copies {
        let opened = if copy.meta.opened == 0 {
            fs::metadata(&copy.data)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
                .map(|since| since.as_secs())
                .unwrap_or(now)
        } else {
            copy.meta.opened
        };
        if !copy.meta.unsent && now.saturating_sub(opened) >= OLD_AFTER.as_secs() {
            remove_copy(&copy.data, folder);
        } else {
            left.push((copy.data, copy.size, opened, copy.meta.unsent));
        }
    }
    let mut total: u64 = left.iter().map(|(_, size, _, _)| *size).sum();
    left.sort_by_key(|(_, _, opened, _)| *opened);
    for (data, size, _, unsent) in left {
        if total <= MOST_BYTES {
            break;
        }
        if !unsent {
            remove_copy(&data, folder);
            total = total.saturating_sub(size);
        }
    }
}

/// Puts every copy with unsent changes into Downloads, then removes the workspace's copies.
/// A copy whose changes could not be put in Downloads stays. Answers how many files went
/// into Downloads.
pub fn flush_and_remove(folder: &Path) -> usize {
    let mut copies = Vec::new();
    staged_copies(folder, &mut copies);
    let mut saved = 0;
    let mut kept = false;
    for copy in copies {
        if copy.meta.unsent {
            let name = copy
                .meta
                .value
                .as_deref()
                .map(name_of)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| {
                    copy.data
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                });
            if !name.is_empty() && put_in_downloads(&copy.data, &name).is_ok() {
                saved += 1;
                remove_copy(&copy.data, folder);
            } else {
                kept = true;
            }
        } else {
            remove_copy(&copy.data, folder);
        }
    }
    if !kept && folder.is_dir() {
        let _ = fs::remove_dir_all(folder);
    }
    saved
}

/// One Cloud copy in view: where its row is and how to reach the machine that holds it.
#[derive(Clone)]
pub struct CloudFile {
    /// The workspace's id on Cloud.
    pub workspace: String,
    /// The row whose file field holds the file.
    pub at: SheetRef,
    /// The stored value of the row's file field.
    pub value: String,
    /// The file's own name.
    pub name: String,
    /// The folder this workspace's copies live in.
    pub folder: PathBuf,
    /// Where the working copy stands on this computer.
    pub data: PathBuf,
    /// How to ask the machine.
    pub machine: Machine,
}

/// The workspace this computer keeps copies for right now.
struct Active {
    workspace: String,
    folder: PathBuf,
    machine: Machine,
}

/// What this process knows about the Cloud workspace whose copies it keeps.
struct Global {
    active: Option<Active>,
    epoch: u64,
    revisions: HashMap<String, u64>,
    uploads: HashMap<String, Upload>,
}

static STATE: LazyLock<Mutex<Global>> = LazyLock::new(|| {
    Mutex::new(Global {
        active: None,
        epoch: 0,
        revisions: HashMap::new(),
        uploads: HashMap::new(),
    })
});
static CHANGED: AtomicU64 = AtomicU64::new(0);
static WAKE: AtomicU64 = AtomicU64::new(0);

/// Wakes sends waiting on a broken line to try again now.
pub fn retry_now() {
    WAKE.fetch_add(1, Ordering::SeqCst);
}

/// Locks the shared state even when a panic left it poisoned.
fn lock() -> MutexGuard<'static, Global> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts keeping copies for `workspace` in `state_folder`, talking to `machine`. Removes
/// copies that are old or over the room all may take. Returns at once.
pub fn configure(state_folder: &Path, workspace: &str, machine: Machine) {
    stop_uploads();
    if !state_folder.is_dir() {
        tracing::warn!("the state folder is not there for Cloud files");
        return;
    }
    let root = root(state_folder);
    let folder = workspace_folder(&root, workspace);
    for path in [&root, &folder] {
        if let Err(error) = make_private(path) {
            tracing::warn!(reason = %error, "a Cloud files folder could not be made");
            return;
        }
    }
    let cleanup_folder = folder.clone();
    std::thread::Builder::new()
        .name("blank-cloud-cleanup".to_string())
        .spawn(move || cleanup(&cleanup_folder))
        .ok();
    lock().active = Some(Active {
        workspace: workspace.to_string(),
        folder: folder.clone(),
        machine: machine.clone(),
    });
    let mut copies = Vec::new();
    staged_copies(&folder, &mut copies);
    for copy in copies {
        let has_row = copy
            .meta
            .at
            .as_ref()
            .is_some_and(|at| !at.kind.is_empty() && !at.key.is_empty());
        if copy.meta.unsent && has_row {
            let file = file_from_path(workspace, &folder, &copy.data, machine.clone());
            start_sending(&file);
        }
    }
}

/// Stops keeping copies for any workspace. The copies on disk stay.
pub fn clear() {
    stop_uploads();
}

/// Whether this computer is keeping Cloud copies right now.
pub fn is_active() -> bool {
    lock().active.is_some()
}

/// A copy of the active workspace's state for work done off the window's thread.
fn active_copy() -> Option<(String, PathBuf, Machine)> {
    lock().active.as_ref().map(|active| {
        (
            active.workspace.clone(),
            active.folder.clone(),
            active.machine.clone(),
        )
    })
}

/// The working copy for the file `value` of the row `at`, when Cloud is set up.
pub fn file_for(at: &SheetRef, value: &str) -> Option<CloudFile> {
    let (workspace, folder, machine) = active_copy()?;
    let data = copy_path(&folder, value)?;
    Some(CloudFile {
        workspace,
        at: at.clone(),
        value: value.to_string(),
        name: blank_core::file_field::file_name(value),
        folder,
        data,
        machine,
    })
}
/// A copy made from a file found by walking a workspace's copy folder, with its value read
/// from its place there.
pub fn file_from_path(workspace: &str, folder: &Path, data: &Path, machine: Machine) -> CloudFile {
    let derived = data
        .strip_prefix(folder)
        .map(|relative| {
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_default();
    let meta = read_meta(data);
    let value = meta.value.unwrap_or(derived);
    let at = meta.at.unwrap_or_else(|| SheetRef {
        kind: String::new(),
        key: String::new(),
    });
    CloudFile {
        workspace: workspace.to_string(),
        at,
        name: name_of(&value),
        value,
        folder: folder.to_path_buf(),
        data: data.to_path_buf(),
        machine,
    }
}

/// A stored value's file name.
pub fn name_of(value: &str) -> String {
    blank_core::file_field::file_name(value)
}

/// Puts every unsent copy under `root` into Downloads and removes all copies. Answers how
/// many files were put into Downloads. A copy whose changes could not be saved stays.
pub fn leave_all(root: &Path) -> usize {
    clear();
    let mut saved = 0;
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                saved += flush_and_remove(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
    let _ = fs::remove_dir(root);
    saved
}

/// Tells the open copies that the machine said something changed.
pub fn note_changed() {
    CHANGED.fetch_add(1, Ordering::SeqCst);
}

/// How many times the machine has said something changed.
pub fn changed_generation() -> u64 {
    CHANGED.load(Ordering::SeqCst)
}

/// Marks the working copy as having changes the machine does not have yet. Answers false
/// when Cloud is not set up for this copy.
pub fn mark_unsent(file: &CloudFile, version: Option<String>) -> bool {
    let mut state = lock();
    let Some(active) = &state.active else {
        return false;
    };
    if active.workspace != file.workspace {
        return false;
    }
    let mut meta = read_meta(&file.data);
    meta.version = version;
    meta.unsent = true;
    meta.opened = now_secs();
    meta.at = Some(file.at.clone());
    meta.value = Some(file.value.clone());
    if write_meta(&file.data, &meta).is_err() {
        return false;
    }
    let revision = state.revisions.entry(file.value.clone()).or_insert(0);
    *revision = revision.wrapping_add(1);
    true
}

/// How many times the copy of `value` was marked as having changes to send.
pub fn revision_of(value: &str) -> u64 {
    lock().revisions.get(value).copied().unwrap_or(0)
}

/// How sending a changed copy ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadResult {
    /// The machine now has this version of the file.
    Done { version: String },
    /// Somebody else changed the file while this person had it open.
    Changed,
    /// This person may not change the file.
    ReadOnly,
    /// The row is gone or its file field no longer names this file.
    NoFile,
    /// The machine's disk has no room for the file.
    Full,
    /// The machine could not take the file for another reason.
    Other,
    /// The change went nowhere and Downloads could not take it either, so the copy stays
    /// marked unsent.
    StaysOnComputer,
}

/// How sending one file stands, for the view to poll.
#[derive(Clone, Debug, Default)]
pub struct UploadStatus {
    /// Counts finished sends and failures.
    pub seq: u64,
    /// What the last finished send did.
    pub result: Option<UploadResult>,
    /// When the line first went down in this try.
    pub offline_since: Option<Instant>,
    /// Whether a send is under way.
    pub running: bool,
}

/// One file's send.
#[derive(Default)]
struct Upload {
    seq: u64,
    result: Option<UploadResult>,
    offline_since: Option<Instant>,
    running: bool,
    stop: Stop,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Records how one send ended.
pub fn finish_upload(file: &CloudFile, result: UploadResult) {
    let mut state = lock();
    finish_locked(&mut state, file, result);
}

/// Starts sending an opened copy that still has unsent changes.
pub fn send_unsent(file: &CloudFile) {
    if read_meta(&file.data).unsent {
        let _ = start_sending(file);
    }
}

/// How sending `value` stands, when a send was started for it.
pub fn upload_status(value: &str) -> UploadStatus {
    let state = lock();
    let Some(upload) = state.uploads.get(value) else {
        return UploadStatus::default();
    };
    UploadStatus {
        seq: upload.seq,
        result: upload.result.clone(),
        offline_since: upload.offline_since,
        running: upload.running,
    }
}

/// What the worker needs to send a file.
fn upload_request(file: &CloudFile, version: &str) -> Option<SendFile> {
    let length = fs::metadata(&file.data).ok()?.len();
    Some(
        SendFile::new(Method::Put, "/files", &file.data, 0, length)
            .query("protocol", "1")
            .query("sheet", &file.at.kind)
            .query("key", &file.at.key)
            .query("value", &file.value)
            .header("If-Match", &format!("\"{version}\""))
            .timeouts(Timeouts {
                connect: Duration::from_secs(10),
                silent: Duration::from_secs(60),
            }),
    )
}

/// Tells what a refused or broken send means. `None` means try again later.
fn upload_failure(error: &WebError) -> Option<UploadResult> {
    match error {
        WebError::NoConnection | WebError::Starting { .. } | WebError::WriteFailed => None,
        WebError::Refused { status, .. } => Some(match *status {
            412 => UploadResult::Changed,
            403 => UploadResult::ReadOnly,
            404 => UploadResult::NoFile,
            507 => UploadResult::Full,
            _ => UploadResult::Other,
        }),
        WebError::Full => Some(UploadResult::Full),
        _ => Some(UploadResult::Other),
    }
}

/// Runs one file's send until the machine has the newest copy or the attempt fails.
fn upload_worker(file: CloudFile, epoch: u64, stop: Stop) {
    let mut attempts = 0usize;
    loop {
        let (meta, sent_revision) = {
            let state = lock();
            let still = !stop.is_stopped()
                && state.epoch == epoch
                && state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.workspace == file.workspace);
            if !still {
                return;
            }
            (
                read_meta(&file.data),
                state.revisions.get(&file.value).copied().unwrap_or(0),
            )
        };
        if !meta.unsent {
            finish_upload(&file, UploadResult::Other);
            return;
        }
        let Some(version) = meta.version.clone() else {
            finish_failed(&file, UploadResult::Other);
            return;
        };
        let Some(request) =
            upload_request(&file, &version).map(|request| request.stop(stop.clone()))
        else {
            finish_failed(&file, UploadResult::Other);
            return;
        };
        let Some(sent_hash) = file_digest(&file.data) else {
            finish_failed(&file, UploadResult::Other);
            return;
        };
        let answer = blank_client::block_on(async { file.machine.send(request).await });
        if stop.is_stopped() {
            return;
        }
        match answer {
            Ok(answer) => {
                let Some(new_version) = answer
                    .json
                    .as_ref()
                    .and_then(|json| json.get("version"))
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
                else {
                    finish_failed(&file, UploadResult::Other);
                    return;
                };
                if finish_ok(&file, new_version, sent_revision) {
                    continue;
                }
                return;
            }
            Err(error) => match upload_failure(&error) {
                None => {
                    let wake = WAKE.load(Ordering::SeqCst);
                    let wait = match &error {
                        WebError::Starting { retry_after } => {
                            Duration::from_secs((*retry_after).max(1))
                        }
                        _ => {
                            const RETRY_SECS: [u64; 4] = [1, 2, 5, 15];
                            let wait = RETRY_SECS[attempts.min(RETRY_SECS.len() - 1)];
                            attempts = attempts.saturating_add(1);
                            Duration::from_secs(wait)
                        }
                    };
                    lock()
                        .uploads
                        .entry(file.value.clone())
                        .or_default()
                        .offline_since
                        .get_or_insert_with(Instant::now);
                    if sleep_watching(&stop, wait, wake) {
                        return;
                    }
                }
                Some(result) => {
                    if matches!(&error, WebError::Refused { status: 412, .. })
                        && let Some(version) = lost_answer(&file, sent_hash)
                    {
                        if finish_ok(&file, version, sent_revision) {
                            continue;
                        }
                        return;
                    }
                    finish_failed(&file, result);
                    return;
                }
            },
        }
    }
}

/// Records that the machine accepted a save, or that another save came while it was under
/// way. Answers true when the newest changes still need sending.
fn finish_ok(file: &CloudFile, new_version: String, sent_revision: u64) -> bool {
    let mut state = lock();
    let revision = state.revisions.get(&file.value).copied().unwrap_or(0);
    let newer = revision > sent_revision;
    let mut next = read_meta(&file.data);
    next.version = Some(new_version.clone());
    next.opened = now_secs();
    next.at = Some(file.at.clone());
    next.value = Some(file.value.clone());
    next.unsent = newer;
    if write_meta(&file.data, &next).is_err() {
        finish_locked(&mut state, file, UploadResult::Other);
        return false;
    }
    if newer {
        return true;
    }
    finish_locked(
        &mut state,
        file,
        UploadResult::Done {
            version: new_version,
        },
    );
    false
}

/// After a 412, fetches the machine's present file beside the copy. When its bytes are the
/// ones sent, answers the machine's version of them.
fn lost_answer(file: &CloudFile, sent: [u8; 32]) -> Option<String> {
    let target = fetch_target(file);
    let fetch = Fetch::new(&target, Duration::from_secs(60))
        .path("/files")
        .query("protocol", "1")
        .query("sheet", &file.at.kind)
        .query("key", &file.at.key)
        .query("value", &file.value)
        .timeouts(Timeouts {
            connect: Duration::from_secs(10),
            silent: Duration::from_secs(60),
        });
    let result = blank_client::block_on(async { file.machine.fetch(fetch).await });
    let version = match result {
        Ok(Fetched::Saved { etag, .. }) => etag
            .as_deref()
            .map(|tag| tag.trim().trim_matches('"').to_string())
            .filter(|version| !version.is_empty()),
        _ => None,
    };
    let same = version.is_some() && file_digest(&target) == Some(sent);
    let _ = fs::remove_file(&target);
    if same { version } else { None }
}

/// Sets how one send ended while its state is held.
fn finish_locked(state: &mut Global, file: &CloudFile, result: UploadResult) {
    let upload = state.uploads.entry(file.value.clone()).or_default();
    upload.seq = upload.seq.wrapping_add(1);
    upload.result = Some(result);
    upload.offline_since = None;
    upload.running = false;
}

/// Puts a copy whose save failed into Downloads with ` (your version)` and stops sending
/// it. When Downloads cannot take it, the copy stays marked unsent.
fn finish_failed(file: &CloudFile, result: UploadResult) {
    let mut state = lock();
    if save_yours(&file.data, &file.name).is_err() {
        finish_locked(&mut state, file, UploadResult::StaysOnComputer);
        return;
    }
    let mut next = read_meta(&file.data);
    next.version = None;
    next.unsent = false;
    next.opened = now_secs();
    next.at = Some(file.at.clone());
    next.value = Some(file.value.clone());
    let result = if write_meta(&file.data, &next).is_err() {
        UploadResult::Other
    } else {
        result
    };
    finish_locked(&mut state, file, result);
}

/// Sleeps for `wait`, stopping early when `stop` is asked or `retry_now` wakes the line.
fn sleep_watching(stop: &Stop, wait: Duration, wake: u64) -> bool {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if stop.is_stopped() {
            return true;
        }
        if WAKE.load(Ordering::SeqCst) != wake {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    stop.is_stopped()
}

/// Stops every send and forgets it, leaving each unsent copy as it is.
fn stop_uploads() {
    let mut handles = Vec::new();
    {
        let mut state = lock();
        state.epoch = state.epoch.wrapping_add(1);
        state.active = None;
        for upload in state.uploads.drain().map(|(_, upload)| upload) {
            upload.stop.stop();
            if let Some(thread) = upload.thread {
                handles.push(thread);
            }
        }
    }
    for handle in handles {
        let _ = handle.join();
    }
}

/// Waits at most `limit` for sends under way, then stops what is left. Copies still unsent
/// stay marked for the next start.
pub fn finish_for_quit(limit: Duration) {
    let deadline = Instant::now() + limit;
    loop {
        let (running, offline) = {
            let state = lock();
            let running: Vec<_> = state
                .uploads
                .values()
                .filter(|upload| upload.running)
                .collect();
            (
                running.len(),
                running.iter().all(|upload| upload.offline_since.is_some()),
            )
        };
        if running == 0 || offline || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    stop_uploads();
}

/// Starts sending a changed copy to its machine, unless one is under way.
pub fn start_sending(file: &CloudFile) -> bool {
    let mut state = lock();
    let Some(active) = &state.active else {
        return false;
    };
    if active.workspace != file.workspace {
        return false;
    }
    let epoch = state.epoch;
    let upload = state.uploads.entry(file.value.clone()).or_default();
    if upload.running {
        return true;
    }
    upload.running = true;
    upload.result = None;
    upload.offline_since = None;
    let stop = Stop::new();
    upload.stop = stop.clone();
    let file = file.clone();
    upload.thread = std::thread::Builder::new()
        .name("blank-cloud-send".to_string())
        .spawn(move || upload_worker(file, epoch, stop))
        .ok();
    true
}

/// Where a fetch writes before the working copy takes it, so the copy's place changes only
/// under the lock and only when nothing newer is waiting to be sent.
pub fn fetch_target(file: &CloudFile) -> PathBuf {
    let parent = file.data.parent().unwrap_or_else(|| Path::new("."));
    let name = file
        .data
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let serial = META_SERIAL.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".{name}.{}.{serial}.blankpart", std::process::id()))
}

/// Moves a fetched file into the copy's place and records its version, unless the copy has
/// changes the machine does not have yet or a send is under way. `target` is `None` when the
/// machine said the copy was already the right version.
pub fn finish_fetch(file: &CloudFile, target: Option<&Path>, version: Option<&str>) -> bool {
    let state = lock();
    let Some(active) = &state.active else {
        if let Some(target) = target {
            let _ = fs::remove_file(target);
        }
        return false;
    };
    if active.workspace != file.workspace {
        if let Some(target) = target {
            let _ = fs::remove_file(target);
        }
        return false;
    }
    let busy = state
        .uploads
        .get(&file.value)
        .is_some_and(|upload| upload.running);
    let meta = read_meta(&file.data);
    if meta.unsent || busy {
        if let Some(target) = target {
            let _ = fs::remove_file(target);
        }
        return false;
    }
    if let Some(target) = target {
        if file
            .data
            .parent()
            .is_some_and(|parent| make_private(parent).is_err())
        {
            let _ = fs::remove_file(target);
            return false;
        }
        if fs::rename(target, &file.data).is_err() {
            let _ = fs::remove_file(&file.data);
            if fs::rename(target, &file.data).is_err() {
                let _ = fs::remove_file(target);
                return false;
            }
        }
    }
    let mut next = meta;
    if let Some(version) = version {
        next.version = Some(version.to_string());
    }
    next.opened = now_secs();
    next.at = Some(file.at.clone());
    next.value = Some(file.value.clone());
    next.unsent = false;
    write_meta(&file.data, &next).is_ok()
}

/// Sends `source` to the machine as a new file named `name`. Answers the stored value the
/// row's file field is to hold.
pub async fn upload_new(source: PathBuf, name: String) -> Result<String, WebError> {
    let Some((_, _, machine)) = active_copy() else {
        return Err(WebError::Other);
    };
    let length = fs::metadata(&source).map_err(|_| WebError::Other)?.len();
    let request = SendFile::new(Method::Post, "/files", &source, 0, length)
        .query("protocol", "1")
        .query("name", &name)
        .timeouts(Timeouts {
            connect: Duration::from_secs(10),
            silent: Duration::from_secs(60),
        });
    let answer = machine.send(request).await?;
    answer
        .json
        .as_ref()
        .and_then(|json| json.get("value"))
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or(WebError::Other)
}

/// SHA-256 of a file's bytes, read in pieces so a big file is never held in memory.
pub fn file_digest(path: &Path) -> Option<[u8; 32]> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&hasher.finalize());
    Some(out)
}
