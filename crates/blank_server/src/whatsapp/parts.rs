//! Files that windows hand over and fetch, part by part. A file that is handed over lies in
//! the folder of WhatsApp's files, and a message or template takes it from there.

use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use blank_db::Database;
use blank_protocol::{
    Failure, code,
    whatsapp::{FileOf, FilePart, FilePut, FileTaken, MOST_PART_BYTES},
};
use blank_whatsapp::FileRef;

use super::{catalog::pictures::on_screen, files, reading::failed};
use crate::{files::own_file_name, shared::Shared};

/// What a file is called until its last part is there.
const UNFINISHED: &str = ".unfinished";

/// The longest name of a file, in bytes, without its ending.
const LONGEST_NAME: usize = 120;

/// Gives a part of a file, such as the photo of a message or of a product.
pub(super) async fn give(
    shared: &Shared,
    db: &Database,
    asked: FileOf,
) -> Result<FilePart, Failure> {
    if !files::is_of_messages(&asked.path) {
        let picture = on_screen(shared, db, &asked.path).await.map_err(failed)?;
        let picture = picture.ok_or_else(|| wont_work("This file"))?;
        let part = picture
            .iter()
            .skip(asked.from.try_into().unwrap_or(usize::MAX));
        let part: Vec<u8> = part.take(MOST_PART_BYTES as usize).copied().collect();
        return Ok(FilePart {
            bytes: STANDARD.encode(part),
            size: picture.len() as u64,
        });
    }
    if !db.whatsapp_opens(&asked.path).await.map_err(failed)? {
        return Err(wont_work("This file"));
    }
    let workspace = workspace(shared)?;
    let part = on_disk(move || {
        let file = FileRef {
            path: Some(asked.path),
            ..FileRef::default()
        };
        let Some(found) = files::handed_over(&workspace, &file) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let mut file = fs::File::open(&found.at)?;
        file.seek(SeekFrom::Start(asked.from))?;
        let mut bytes = Vec::new();
        file.take(MOST_PART_BYTES).read_to_end(&mut bytes)?;
        Ok(FilePart {
            bytes: STANDARD.encode(bytes),
            size: found.file.size,
        })
    });
    part.await.map_err(|_| wont_work("This file"))
}

/// Takes the next part of a file, and says how messages name it once it is whole.
pub(super) async fn take(
    shared: &Shared,
    db: &Database,
    asked: FilePut,
) -> Result<FileTaken, Failure> {
    may(db).await?;
    let workspace = workspace(shared)?;
    let name = safe_name(&asked.name);
    let bytes = STANDARD.decode(&asked.bytes).ok();
    let bytes = bytes.filter(|bytes| bytes.len() as u64 <= MOST_PART_BYTES);
    let Some(bytes) = bytes else {
        return Err(wont_work(&name));
    };
    // Only who began a file goes on with it.
    let goes_on = asked.upload.as_deref().map(files::called);
    if let Some(folder) = &goes_on
        && !db.whatsapp_handed_over(folder).await.map_err(failed)?
    {
        return Err(wont_work(&name));
    }
    let called = name.clone();
    let taken = on_disk(move || add(&workspace, asked.upload, &name, &bytes, asked.last));
    let taken = taken.await.map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::FileTooLarge => wont_work(&called),
        _ => failed(error.into()),
    })?;
    if goes_on.is_none() {
        let kept = db.whatsapp_hand_over(&files::called(&taken.upload));
        kept.await.map_err(failed)?;
    }
    Ok(taken)
}

/// Puts a part behind the others. Nothing can be added to a file that is whole.
fn add(
    workspace: &Path,
    upload: Option<String>,
    name: &str,
    bytes: &[u8],
    last: bool,
) -> io::Result<FileTaken> {
    let (folder, upload) = match upload {
        None => {
            let (folder, path) = files::new_place(workspace)?;
            fs::File::create_new(folder.join(UNFINISHED))?;
            let (_, upload) = path.rsplit_once('/').ok_or(io::ErrorKind::NotFound)?;
            (folder, upload.to_string())
        }
        Some(upload) => {
            let folder = files::place(workspace, &upload).ok_or(io::ErrorKind::NotFound)?;
            (folder, upload)
        }
    };
    let unfinished = folder.join(UNFINISHED);
    let mut file = fs::OpenOptions::new().append(true).open(&unfinished)?;
    if file.metadata()?.len() + bytes.len() as u64 > files::MOST_READ {
        drop(file);
        fs::remove_dir_all(&folder)?;
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    file.write_all(bytes)?;
    drop(file);
    let file = match last {
        true => {
            fs::rename(unfinished, folder.join(name))?;
            files::in_place(workspace, &upload, name)
        }
        false => None,
    };
    Ok(FileTaken { upload, file })
}

/// The name of a file as every computer can keep it.
fn safe_name(name: &str) -> String {
    let kept = |sign: char| match sign {
        ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        sign => sign,
    };
    let name = own_file_name(name)
        .chars()
        .filter(|sign| !sign.is_control());
    let name: String = name.map(kept).collect();
    let name = name.trim_matches([' ', '.']);
    let (name, ending) = match name.rsplit_once('.') {
        Some((name, ending)) if ending.len() <= 10 => (name, format!(".{ending}")),
        _ => (name, String::new()),
    };
    let end = name.floor_char_boundary(LONGEST_NAME);
    match &name[..end] {
        "" => format!("file{ending}"),
        name => format!("{name}{ending}"),
    }
}

/// Files belong to messages and to templates, and who writes one of them hands files over.
async fn may(db: &Database) -> Result<(), Failure> {
    for table in ["whatsapp.messages", "whatsapp.templates"] {
        if db.whatsapp_allows(table, "INSERT").await.map_err(failed)? {
            return Ok(());
        }
    }
    Err(Failure::new(code::FAILED, blank_db::NOT_ALLOWED))
}

fn workspace(shared: &Shared) -> Result<PathBuf, Failure> {
    let folder = shared.folder().map(PathBuf::from);
    folder.ok_or_else(|| failed(anyhow::anyhow!("the workspace has no folder")))
}

fn wont_work(name: &str) -> Failure {
    Failure::new(code::FAILED, format!("{name} won't work here."))
}

async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_their_folder() {
        assert_eq!(safe_name("C:\\Photos\\Sink: old.JPG"), "Sink- old.JPG");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name(" .. "), "file");
        assert_eq!(safe_name(".env"), "env");
        let long = format!("{}.pdf", "ä".repeat(300));
        assert_eq!(safe_name(&long), format!("{}.pdf", "ä".repeat(60)));
    }
}
