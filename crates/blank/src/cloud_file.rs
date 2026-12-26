//! The copies of a business's files that Cloud keeps on this computer.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use blank_core::file_field::file_parts;
use blank_core::{Json, JsonMap, SheetRef, parse_json};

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
        path.push(part);
    }
    Some(path)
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

/// Reads the sidecar beside the copy at `data`. A missing or broken one reads as empty.
pub fn read_meta(data: &Path) -> Meta {
    let Some(text) = fs::read_to_string(meta_path(data)).ok() else {
        return Meta::default();
    };
    let Some(json) = parse_json(&text) else {
        return Meta::default();
    };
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
