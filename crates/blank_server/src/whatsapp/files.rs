//! Files of messages: found where somebody says they lie, kept with the workspace, and handed
//! to Meta once.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use blank_core::file_field::path_in;
use blank_db::Database;
use blank_whatsapp::{FileRef, Refusal, rules::files::Attached};
use rand::{RngExt, distr::Alphanumeric};

use super::{
    functions::{By, Work},
    photo, voice,
};

/// The folder for them, inside the workspace's files folder.
const FOLDER: &str = "whatsapp";

/// The most bytes of a file that is read whole, such as a photo before it is made smaller.
pub(super) const MOST_READ: u64 = 100 * 1024 * 1024;

/// The most bytes of a sound that Meta takes.
const MOST_VOICE: u64 = 16 * 1024 * 1024;

/// What a file is sent as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    As(Attached),
    Voice,
    /// A picture on a screen of a flow.
    InFlow,
}

/// A file that is there, before anything was done with it.
pub(super) struct Found {
    pub(super) at: PathBuf,
    pub(super) file: FileRef,
}

/// Finds a file that a function names. Somebody who presses a button handed it over before, or
/// takes it from what they see; an agent names one in its own folders. Nothing when the person
/// may not open it, as if it weren't there.
pub(super) async fn given(work: &Work, file: &FileRef) -> Option<Found> {
    let workspace = work.shared.folder()?;
    let path = file.path.as_deref()?;
    match work.by {
        By::Hand => {
            let found = handed_over(workspace, file)?;
            opens(&work.db, path).await.then_some(found)
        }
        By::Agent { turn } => {
            let turn = work.shared.file_turn(turn)?;
            // All files are the owner's, and so their agent's too.
            let free = work.person.admin();
            turn.prepare(&work.db, free).await;
            let found = named(workspace, &turn.folders(), path)?;
            match of_messages(workspace, &found.at).filter(|_| !free) {
                Some(path) => opens(&work.db, &path).await.then_some(found),
                None => Some(found),
            }
        }
    }
}

/// What [`given`] finds nothing for is refused with the same words whether it is there or not.
pub(super) fn not_there(work: &Work, at: &str, file: &FileRef) -> Refusal {
    match (work.by, &file.path) {
        (By::Agent { .. }, Some(path)) => {
            let why = format!("There is no file {path} in the folders you may use.");
            Refusal::at(at, why).next("the full path of a file you may use: the guide on files")
        }
        (_, Some(path)) if file.name.is_empty() => {
            Refusal::at(at, format!("There is no file {path}."))
        }
        _ => wont_work(at, &file.name),
    }
}

/// Whether the person may open this file of messages.
async fn opens(db: &Database, path: &str) -> bool {
    let opens = db.whatsapp_opens(path).await;
    opens.unwrap_or_else(|error| {
        tracing::warn!(reason = %error.root_cause(), "nobody knows who may open a file");
        false
    })
}

/// The path of a file as messages name it, when it is one of theirs.
fn of_messages(workspace: &Path, at: &Path) -> Option<String> {
    let all = path_in(workspace, FOLDER)?.canonicalize().ok()?;
    let inside = at.strip_prefix(all).ok()?.to_str()?;
    Some(format!("{FOLDER}/{inside}"))
}

/// Whether a file lies in the folder for the files of messages.
pub(super) fn is_of_messages(path: &str) -> bool {
    let inside = path.strip_prefix(FOLDER);
    inside.is_some_and(|inside| inside.starts_with('/'))
}

/// Looks at a file that a form handed over before.
pub(super) fn handed_over(workspace: &Path, file: &FileRef) -> Option<Found> {
    let path = file.path.as_deref()?;
    let at = path_in(workspace, path).filter(|_| is_of_messages(path))?;
    let mut found = found(at)?;
    found.file.path = Some(path.to_string());
    Some(found)
}

/// How the folder that [`new_place`] made is named, by the last part of its path.
pub(super) fn called(random: &str) -> String {
    format!("{FOLDER}/{random}")
}

/// The folder that [`new_place`] made, by the last part of its path.
pub(super) fn place(workspace: &Path, random: &str) -> Option<PathBuf> {
    let made = random.len() == 12 && random.bytes().all(|byte| byte.is_ascii_alphanumeric());
    path_in(workspace, &called(random)).filter(|_| made)
}

/// The file in such a folder, as messages name it.
pub(super) fn in_place(workspace: &Path, random: &str, name: &str) -> Option<FileRef> {
    let file = FileRef {
        path: Some(format!("{}/{name}", called(random))),
        ..FileRef::default()
    };
    handed_over(workspace, &file).map(|found| found.file)
}

/// Looks at a file that an agent names: by its full path, or as a file field holds it. It has
/// to lie in one of the folders that the agent may use.
fn named(workspace: &Path, folders: &[PathBuf], path: &str) -> Option<Found> {
    let at = match Path::new(path).is_absolute() {
        true => PathBuf::from(path),
        false => path_in(workspace, path)?,
    };
    // A link must not lead out of the folders.
    let at = at.canonicalize().ok()?;
    let inside = folders.iter().any(|folder| {
        let folder = folder.canonicalize();
        folder.is_ok_and(|folder| at.starts_with(folder))
    });
    found(at).filter(|_| inside)
}

fn found(at: PathBuf) -> Option<Found> {
    let about = fs::symlink_metadata(&at).ok().filter(|at| at.is_file())?;
    let name = at.file_name()?.to_str()?.to_string();
    let file = FileRef {
        mime: mime(&name).unwrap_or_default().to_string(),
        size: about.len(),
        name,
        ..FileRef::default()
    };
    Some(Found { at, file })
}

/// What kind of file this is, by the end of its name.
pub(super) fn mime(name: &str) -> Option<&'static str> {
    let (_, ending) = name.rsplit_once('.')?;
    Some(match ending.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "3gp" => "video/3gpp",
        "pdf" => "application/pdf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "txt" => "text/plain",
        "ogg" | "opus" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "amr" => "audio/amr",
        "wav" => "audio/wav",
        _ => return None,
    })
}

/// What is wrong with a file, as far as it can be seen without opening it.
pub(super) fn wrong(goes: Goes, at: &str, file: &FileRef) -> Option<Refusal> {
    match goes {
        Goes::As(attached) => attached.wrong(at, file),
        Goes::InFlow => None,
        Goes::Voice if !file.mime.starts_with("audio/") => Some(wont_work(at, &file.name)),
        // Blank makes the first two much smaller.
        Goes::Voice => {
            let small = matches!(&*file.mime, "audio/wav" | "audio/ogg");
            let most = if small { MOST_READ } else { MOST_VOICE };
            (file.size > most).then(|| voice_too_long(at))
        }
    }
}

fn voice_too_long(at: &str) -> Refusal {
    Refusal::at(at, "Voice messages can be up to 16 MB.").next("a shorter one")
}

pub(super) fn wont_work(at: &str, name: &str) -> Refusal {
    Refusal::at(at, format!("{name} won't work here."))
}

/// A file that lies in the workspace as it goes out, with the seconds of a voice message.
pub(super) struct Kept {
    pub(super) file: FileRef,
    pub(super) seconds: u32,
}

/// Puts a file with the others of WhatsApp, in the form Meta takes. Nothing when it isn't what
/// it says it is.
pub(super) async fn keep(
    workspace: &Path,
    found: Found,
    goes: Goes,
) -> anyhow::Result<Option<Kept>> {
    let workspace = workspace.to_path_buf();
    // Photos and sound take a while.
    tokio::task::spawn_blocking(move || put(&workspace, found, goes)).await?
}

fn put(
    workspace: &Path,
    Found { at, mut file }: Found,
    goes: Goes,
) -> anyhow::Result<Option<Kept>> {
    let mut seconds = 0;
    let made = match goes {
        Goes::As(Attached::Photo) | Goes::InFlow => {
            let fit = match goes {
                Goes::InFlow => photo::fit_in_flow,
                _ => photo::fit,
            };
            let Some(photo) = read(&at)?.and_then(fit) else {
                return Ok(None);
            };
            (file.width, file.height) = (Some(photo.width), Some(photo.height));
            let same = photo.bytes.len() as u64 == file.size && photo.mime == file.mime;
            file.mime = photo.mime.to_string();
            (!same).then_some((photo.bytes, photo.ending))
        }
        Goes::Voice => match read(&at)?.and_then(voice::of) {
            Some(voice) => {
                seconds = voice.seconds;
                file.mime = "audio/ogg; codecs=opus".to_string();
                Some((voice.bytes, "ogg"))
            }
            // The others arrive as a sound, without the look of a voice message.
            None if file.mime == "audio/wav" || file.mime == "audio/ogg" => return Ok(None),
            None => None,
        },
        Goes::As(_) => None,
    };
    if made.is_none() && file.path.is_some() {
        return Ok(Some(Kept { file, seconds }));
    }
    let (folder, path) = new_place(workspace)?;
    if let Some((bytes, ending)) = made {
        let name = file
            .name
            .rsplit_once('.')
            .map_or(&*file.name, |name| name.0);
        file.name = format!("{name}.{ending}");
        file.size = bytes.len() as u64;
        fs::write(folder.join(&file.name), bytes)?;
    } else {
        file.size = fs::copy(at, folder.join(&file.name))?;
    }
    file.path = Some(format!("{path}/{}", file.name));
    Ok(Some(Kept { file, seconds }))
}

/// Makes a folder that nobody can guess, and says how a file in it is named.
pub(super) fn new_place(workspace: &Path) -> io::Result<(PathBuf, String)> {
    let random = rand::rng().sample_iter(Alphanumeric).take(12);
    let path = format!("{FOLDER}/{}", random.map(char::from).collect::<String>());
    let folder = path_in(workspace, &path).ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(&folder)?;
    Ok((folder, path))
}

fn read(at: &Path) -> io::Result<Option<Vec<u8>>> {
    let small = fs::metadata(at)?.len() <= MOST_READ;
    small.then(|| fs::read(at)).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_reaches_only_its_folders() -> io::Result<()> {
        let name = format!("blank-whatsapp-files-{}", std::process::id());
        let workspace = std::env::temp_dir().join(name);
        let files = workspace.join("files");
        fs::create_dir_all(files.join("a"))?;
        fs::write(files.join("a/Quote.pdf"), "%PDF")?;
        fs::write(workspace.join("key.txt"), "secret")?;

        let folders = [files.clone()];
        let named = |path: &str| named(&workspace, &folders, path).map(|found| found.file);
        let full = files.join("a/Quote.pdf");
        let quote = named(full.to_str().unwrap()).unwrap();
        assert_eq!((quote.size, &*quote.mime), (4, "application/pdf"));
        assert!(named("a/Quote.pdf") == Some(quote));
        for out in ["../key.txt", "a/../../key.txt", "a", "a/Other.pdf"] {
            assert!(named(out).is_none(), "{out}");
        }
        assert!(named(workspace.join("key.txt").to_str().unwrap()).is_none());
        fs::remove_dir_all(workspace)
    }
}
