//! Where a file field's file sits in the workspace and how a file is copied into it.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, bail};
use blank_core::file_field::file_parts;
use rand::{RngExt, distr::Alphanumeric};

pub use blank_core::file_field::{FILES_FOLDER, file_name, path_in};

/// The full path in this window's workspace that a stored value names.
pub fn path_for(value: &str) -> Option<PathBuf> {
    path_in(&crate::store::state_folder()?, value)
}

/// Whether a non-empty valid value names a file that is not in the workspace's files
/// folder. An empty or refused value is not missing.
pub fn is_missing(value: &str) -> bool {
    if file_parts(value).is_none() {
        return false;
    }
    path_for(value).is_none_or(|path| !path.is_file())
}

/// Copies `source` into a new folder inside `workspace`'s files folder and gives the stored
/// value that names the copy. The original stays where it was.
pub fn copy_into_files(workspace: &Path, source: &Path) -> anyhow::Result<String> {
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .context("the file's name is not text Blank can store")?;
    if name.is_empty() || name == "." || name == ".." {
        bail!("the path has no file name");
    }
    let metadata = fs::metadata(source).context("read the file")?;
    if !metadata.is_file() {
        bail!("the path is not a file");
    }
    let folder = workspace.join(FILES_FOLDER);
    fs::create_dir_all(&folder).context("make the files folder")?;
    for _ in 0..8 {
        let random: String = rand::rng()
            .sample_iter(&Alphanumeric)
            .take(12)
            .map(char::from)
            .collect();
        let destination = folder.join(&random);
        match fs::create_dir(&destination) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("make a folder for the file"),
        }
        let copied = destination.join(name);
        if let Err(error) = fs::copy(source, &copied) {
            let _ = fs::remove_dir_all(&destination);
            return Err(error).context("copy the file");
        }
        return Ok(format!("{random}/{name}"));
    }
    bail!("could not make a new folder for the file");
}
