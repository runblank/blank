//! Files with a secret in them, which only the server's own user may read.

use std::{io::Write, path::Path};

/// Makes the folder at `path` when it is missing, for its owner alone.
pub(crate) fn make_folder(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Writes `bytes` to `path`, whole and replaced in one step, in a file only its owner can
/// read from the start. Its folder is made when it is missing, for the owner alone.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let bad_name = || std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad file name");
    let folder = path.parent().ok_or_else(bad_name)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(bad_name)?;
    make_folder(folder)?;
    let temp = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Removes the file at `path`. One that isn't there is no mistake.
pub(crate) fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
