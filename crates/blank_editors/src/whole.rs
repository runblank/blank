//! Changing a file as a whole. The work is done on a copy in a folder of its own, which then
//! takes the file's place in one step, as long as the file still holds what it held.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

/// A copy of a file in a folder of its own. The folder goes away with it.
pub struct FileCopy {
    folder: PathBuf,
    file: PathBuf,
    held: String,
}

impl FileCopy {
    /// Copies the file at `path` into `folder`, which has nothing else in it.
    pub fn make(folder: PathBuf, path: &Path) -> io::Result<FileCopy> {
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let mut copy = FileCopy {
            file: folder.join(name),
            folder,
            held: String::new(),
        };
        fs::copy(path, &copy.file)?;
        copy.held = hash_of(&copy.file)?;
        Ok(copy)
    }

    /// The folder with the copy.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The copy itself. It has the file's name.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// What the file held when it was copied, as [`hash_of`] gives it.
    pub fn held(&self) -> &str {
        &self.held
    }
}

impl Drop for FileCopy {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.folder) {
            tracing::warn!(%error, "a copy of a file was left in place");
        }
    }
}

/// Why a file wasn't replaced, or not read. It is as it was.
#[derive(Debug)]
pub enum NotReplaced {
    /// It holds something else now.
    Changed,
    /// Another program has it open.
    Open,
    /// It is not there.
    Gone,
    Disk(io::Error),
}

impl From<io::Error> for NotReplaced {
    fn from(error: io::Error) -> NotReplaced {
        // What Windows says when another program holds the file.
        let open = cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33));
        match error.kind() {
            _ if open => NotReplaced::Open,
            io::ErrorKind::NotFound => NotReplaced::Gone,
            _ => NotReplaced::Disk(error),
        }
    }
}

/// What a file holds, as the SHA-256 of it in hex.
pub fn hash_of(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut piece = vec![0; 64 * 1024];
    loop {
        match io::Read::read(&mut file, &mut piece)? {
            0 => break,
            read => hasher.update(&piece[..read]),
        }
    }
    let hash = hasher.finalize();
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Whether Excel, Word or LibreOffice says with a file beside this one that it has it open.
pub fn is_open_elsewhere(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    // Word leaves out the first letters of a longer name.
    let shorter = |left: usize| format!("~${}", name.chars().skip(left).collect::<String>());
    let beside = [
        shorter(0),
        shorter(1),
        shorter(2),
        format!(".~lock.{name}#"),
    ];
    beside.iter().any(|name| path.with_file_name(name).exists())
}

/// Puts the file at `new` in the place of the one at `path`, when that still holds `held` and
/// no other program has it open. What it held is kept at `keep` first.
pub fn replace(
    new: &Path,
    path: &Path,
    held: &str,
    keep: Option<&Path>,
) -> Result<(), NotReplaced> {
    if is_open_elsewhere(path) {
        return Err(NotReplaced::Open);
    }
    if hash_of(path)? != held {
        return Err(NotReplaced::Changed);
    }
    if let Some(keep) = keep {
        fs::copy(path, keep)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let beside = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let written = (|| {
        fs::copy(new, &beside)?;
        fs::set_permissions(&beside, fs::metadata(path)?.permissions())?;
        fs::File::open(&beside)?.sync_all()?;
        fs::rename(&beside, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&beside);
    }
    Ok(written?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_only_replaced_as_it_was() {
        let folder = std::env::temp_dir().join(format!("blank-whole-{}", std::process::id()));
        let work = folder.join("work");
        fs::create_dir_all(&work).unwrap();
        let (path, kept) = (folder.join("Price list.docx"), folder.join("kept"));
        fs::write(&path, "before").unwrap();
        let copy = FileCopy::make(work.clone(), &path).unwrap();
        fs::write(copy.file(), "after").unwrap();
        let replace = |held: &str| replace(copy.file(), &path, held, Some(&kept));

        fs::write(folder.join("~$ice list.docx"), "").unwrap();
        assert!(matches!(replace(copy.held()), Err(NotReplaced::Open)));
        fs::remove_file(folder.join("~$ice list.docx")).unwrap();
        assert!(matches!(replace("other"), Err(NotReplaced::Changed)));
        assert_eq!(fs::read(&path).unwrap(), b"before");

        replace(copy.held()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"after");
        assert_eq!(fs::read(&kept).unwrap(), b"before");
        drop(copy);
        assert!(!work.exists());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        fs::remove_dir_all(&folder).unwrap();
    }
}
