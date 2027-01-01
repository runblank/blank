//! Files that came in: fetched from Meta in the background and kept with the workspace, each
//! tried again until it is here. Meta keeps one for a week.

use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};

use blank_db::{
    Database, Stored, WhatsAppBy, WhatsAppCall, WhatsAppFile, WhatsAppFileOf, WhatsAppNumber,
};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::events::{Spoken, spoken};
use futures_util::{StreamExt, stream};
use serde_json::{Map, Value, json};

use super::{files, flows::answers, meta::Meta, news};
use crate::shared::Shared;

/// How many files are fetched at the same time, and how many are read from the list at once.
const TOGETHER: usize = 3;
const AT_ONCE: u32 = 30;

/// The most bytes one file may have. Meta's own limit is 100 MB.
const MOST_BYTES: u64 = 110 * 1024 * 1024;

/// The most bytes the picture of an ad may have.
const MOST_PICTURE: usize = 8 * 1024 * 1024;

/// How long files are tried that Meta doesn't give.
const TRIED_FOR: i64 = 8 * 24 * 60 * 60;

/// The shortest and the longest time between two tries, in seconds.
const TRIED_AGAIN: (i64, i64) = (5, 60 * 60);

/// How often the list is looked at when nothing new came in.
const LOOKS: Duration = Duration::from_secs(20);

/// The most bytes the name of a file may have before its ending.
const MOST_NAME: usize = 160;

/// Fetches files for as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    loop {
        let more = shared.whatsapp.files.notified();
        if let Some(db) = shared.database().filter(|_| !shared.is_moving()) {
            match db.whatsapp_files_due(AT_ONCE).await {
                Ok(due) if !due.is_empty() => {
                    let each = due.into_iter().map(|file| one(&shared, &db, file));
                    stream::iter(each).buffer_unordered(TOGETHER).count().await;
                    continue;
                }
                Ok(_) => {}
                Err(error) => {
                    let reason = error.root_cause().to_string();
                    tracing::warn!(reason, "the files that came in could not be looked up");
                }
            }
        }
        tokio::select! {
            () = more => {}
            () = tokio::time::sleep(LOOKS) => {}
        }
    }
}

/// Fetches one file, or puts it off.
async fn one(shared: &Arc<Shared>, db: &Database, file: WhatsAppFile) {
    let (place, age) = (file.place, file.age);
    let done = match fetch(shared, db, file).await {
        Ok(()) => return,
        Err(_) if age > TRIED_FOR => db.whatsapp_file_gone(place).await,
        Err(why) => {
            let (soon, late) = TRIED_AGAIN;
            let again = (age / 2).clamp(soon, late) as u32;
            db.whatsapp_file_failed(place, why, again).await
        }
    };
    if let Err(error) = done {
        let reason = error.root_cause().to_string();
        tracing::warn!(reason, "a file that came in could not be put off");
    }
}

/// Fetches one file into the workspace's folder and puts it into its message. Why it didn't
/// work says nothing of the business.
async fn fetch(
    shared: &Arc<Shared>,
    db: &Database,
    file: WhatsAppFile,
) -> Result<(), &'static str> {
    let workspace = shared.folder().ok_or("there is no folder for files")?;
    let number = db.whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[&file.number]);
    let number = number.await.map_err(|_| "its number could not be read")?;
    let account = number.and_then(|number| number.account_id);
    let account = account.ok_or("its number has no account")?;
    let name = match file.of {
        WhatsAppFileOf::Message | WhatsAppFileOf::Answer => safe(&file.name),
        WhatsAppFileOf::Ad => "ad.jpg".to_string(),
        WhatsAppFileOf::Voicemail => "voicemail.ogg".to_string(),
        WhatsAppFileOf::Recording => "call.ogg".to_string(),
        WhatsAppFileOf::Transcript => "call.json".to_string(),
    };
    let (folder, path) = files::new_place(workspace).map_err(|_| "it has no place")?;
    let at = folder.join(&name);
    let fetched = async {
        let mut into = fs::File::create_new(&at).map_err(|_| "it can't be written")?;
        let meta = Meta::of(shared, &account).map_err(|_| "Meta can't be asked")?;
        let mime = match file.of {
            WhatsAppFileOf::Ad => {
                let line = &shared.whatsapp.meta;
                let picture = line.fetch(&file.at_meta, MOST_PICTURE).await;
                let picture = picture.ok_or("the picture is not there")?;
                into.write_all(&picture)
                    .map_err(|_| "it can't be written")?;
                Some("image/jpeg".to_string())
            }
            _ => {
                let took = meta.file(&file.at_meta, &mut into, MOST_BYTES).await;
                took.map_err(|_| "Meta did not give it")?
            }
        };
        let path = format!("{path}/{name}");
        let kept = match file.of {
            WhatsAppFileOf::Message | WhatsAppFileOf::Ad => {
                let (known, seconds) = about(&at, &name, path, mime);
                db.whatsapp_file_came(file.place, known, seconds).await
            }
            WhatsAppFileOf::Answer => {
                let (known, _) = about(&at, &name, path, mime);
                answers::file_came(shared, db, file.place, known).await
            }
            _ => of_call(db, &file, &at, path).await,
        };
        kept.map_err(|_| "what it belongs to could not be changed")
    };
    match fetched.await {
        Ok(Some(chat)) => {
            if file.of == WhatsAppFileOf::Transcript {
                // Its words stand with the call now.
                let _ = fs::remove_dir_all(&folder);
            }
            let parts = match file.of {
                WhatsAppFileOf::Message | WhatsAppFileOf::Answer | WhatsAppFileOf::Ad => {
                    &[Part::Chats, Part::Messages][..]
                }
                _ => &[Part::Calls, Part::Chats, Part::Messages],
            };
            news::changed(shared, parts, Some(&chat));
            Ok(())
        }
        // The message was taken back meanwhile.
        Ok(None) => {
            let _ = fs::remove_dir_all(&folder);
            Ok(())
        }
        Err(why) => {
            let _ = fs::remove_dir_all(&folder);
            Err(why)
        }
    }
}

/// Puts a file into the call it belongs to. Of what was said only the words are kept.
async fn of_call(
    db: &Database,
    file: &WhatsAppFile,
    at: &Path,
    path: String,
) -> anyhow::Result<Option<String>> {
    let (of, customer) = (file.of, file.name.clone());
    let lasts = seconds(at).ok().flatten();
    let said = match of {
        WhatsAppFileOf::Transcript => spoken(&serde_json::from_slice(&fs::read(at)?)?),
        _ => None,
    };
    let change = move |call: &mut WhatsAppCall| match of {
        WhatsAppFileOf::Voicemail => {
            call.voicemail_file = Some(path);
            call.voicemail_seconds = lasts.and_then(|seconds| seconds.try_into().ok());
        }
        WhatsAppFileOf::Recording => call.recording = Some(path),
        _ => {
            let team = call.taken_by.clone().unwrap_or_default();
            let who = |by_customer| if by_customer { &customer } else { &team };
            let said = said.unwrap_or_default();
            let whole = said.iter().map(|said| said.text.as_str());
            let whole = whole.collect::<Vec<_>>().join("\n");
            call.transcript = (!whole.is_empty()).then_some(whole);
            let line = |said: &Spoken| json!({ "who": who(said.by_customer), "text": said.text });
            call.lines = Stored(said.iter().map(line).collect());
        }
    };
    db.whatsapp_call_file_came(file.place, change).await
}

/// What is known of a file once it is here, and how long it lasts when it is sound.
fn about(
    at: &Path,
    name: &str,
    path: String,
    mime: Option<String>,
) -> (Map<String, Value>, Option<u32>) {
    let mut known = Map::new();
    known.insert("path".to_string(), path.into());
    known.insert("name".to_string(), name.into());
    let size = fs::metadata(at).map(|file| file.len()).unwrap_or_default();
    known.insert("size".to_string(), size.into());
    if let Some(mime) = mime {
        known.insert("mime".to_string(), mime.into());
    }
    let reader = image::ImageReader::open(at).and_then(|reader| reader.with_guessed_format());
    if let Ok(Ok((width, height))) = reader.map(image::ImageReader::into_dimensions) {
        known.insert("width".to_string(), width.into());
        known.insert("height".to_string(), height.into());
    }
    (known, seconds(at).ok().flatten())
}

/// How long a voice message lasts. Its last part says how many samples came until then, of
/// which Opus always has 48,000 in a second.
fn seconds(at: &Path) -> io::Result<Option<u32>> {
    let sound = fs::File::open(at)?;
    lasts(sound)
}

fn lasts(mut sound: impl io::Read + io::Seek) -> io::Result<Option<u32>> {
    const LAST: u64 = 128 * 1024;
    let mut head = [0; 64];
    let length = sound.seek(io::SeekFrom::End(0))?;
    sound.rewind()?;
    if sound.read(&mut head)? < head.len() || !head.starts_with(b"OggS") {
        return Ok(None);
    }
    let Some(opus) = head.windows(8).position(|part| part == b"OpusHead") else {
        return Ok(None);
    };
    let before = head.get(opus + 10..opus + 12);
    let before = before.and_then(|two| two.try_into().ok());
    let before = before.map(u16::from_le_bytes).unwrap_or_default();
    sound.seek(io::SeekFrom::Start(length.saturating_sub(LAST)))?;
    let mut end = Vec::new();
    sound.read_to_end(&mut end)?;
    let last = end.windows(14).rposition(|part| part.starts_with(b"OggS"));
    let samples = last.and_then(|at| end[at + 6..at + 14].try_into().ok());
    let samples = samples.map(u64::from_le_bytes).unwrap_or_default();
    let samples = samples.saturating_sub(u64::from(before));
    // Less than a second still shows as one.
    Ok(u32::try_from(samples.div_ceil(48_000)).ok())
}

/// A name for the file that every computer can keep and that stays in its folder.
fn safe(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let plain: String = last
        .chars()
        .map(|letter| match letter {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            letter if letter.is_control() => '_',
            letter => letter,
        })
        .collect();
    let plain = plain.trim_matches(['.', ' ']);
    let (stem, ending) = match plain.rsplit_once('.') {
        Some((stem, ending)) if ending.chars().count() <= 10 => (stem, format!(".{ending}")),
        _ => (plain, String::new()),
    };
    let stem = &stem[..stem.floor_char_boundary(MOST_NAME)];
    match stem.is_empty() {
        true => format!("file{ending}"),
        false => format!("{stem}{ending}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stays_in_its_folder() {
        assert_eq!(safe("Plan of the kitchen.pdf"), "Plan of the kitchen.pdf");
        assert_eq!(safe("../../key.json"), "key.json");
        assert_eq!(safe("C:\\a\\b?.pdf"), "b_.pdf");
        assert_eq!(safe(".."), "file");
        assert_eq!(safe(&"é".repeat(400)).len(), MOST_NAME);
    }

    #[test]
    fn the_last_part_says_how_long_sound_lasts() {
        let part = |samples: u64| {
            let mut part = b"OggS\0\0".to_vec();
            part.extend(samples.to_le_bytes());
            part.extend([0; 14]);
            part
        };
        let mut sound = part(0);
        sound.extend(b"OpusHead\x01\x01\x38\x01");
        sound.extend([0; 40]);
        sound.extend(part(48_000));
        sound.extend(part(48_000 * 14 + 312));
        assert_eq!(lasts(io::Cursor::new(sound)).ok(), Some(Some(14)));
        assert_eq!(lasts(io::Cursor::new(vec![0; 500])).ok(), Some(None));
    }
}
