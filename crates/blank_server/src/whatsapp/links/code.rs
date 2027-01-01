//! The QR code of a link as files to print, which lie with the other files of WhatsApp.

use std::{fs, io::Cursor, path::Path};

use anyhow::Context;
use blank_core::file_field::path_in;
use blank_db::{WhatsAppBy, WhatsAppLink};
use blank_whatsapp::{QrCode, SavedLink};
use image::{DynamicImage, GrayImage, ImageFormat};

use crate::whatsapp::{files, functions::Work};

/// Under this word a link says in which folder its files lie.
const FOLDER: &str = "qr";

/// How many pixels the picture is wide at least.
const PIXELS: u32 = 1050;

/// Writes the files of a link, under its name, and says where they lie. The link works without
/// them too.
pub(super) async fn keep(work: &Work, row: &WhatsAppLink) -> SavedLink {
    let address = row.address.clone().unwrap_or_default();
    match write(work, row, &address).await {
        Ok(folder) => {
            let file = |ending| format!("{folder}/{}", file_name(&row.name, ending));
            SavedLink {
                png: file("png"),
                svg: file("svg"),
                address,
            }
        }
        Err(error) => {
            tracing::warn!(reason = %error.root_cause(), "a QR code could not be written");
            SavedLink {
                address,
                ..SavedLink::default()
            }
        }
    }
}

/// Gives the folder with the files in it.
async fn write(work: &Work, row: &WhatsAppLink, address: &str) -> anyhow::Result<String> {
    let workspace = work.shared.folder().context("there is no workspace")?;
    let workspace = workspace.to_path_buf();
    let code = QrCode::of(address).context("the address is too long for a code")?;
    let had = folder_of(row).map(str::to_string);
    let (known, name) = (had.clone(), row.name.clone());
    let folder = tokio::task::spawn_blocking(move || {
        let (at, folder) = match known.and_then(|known| Some((path_in(&workspace, &known)?, known)))
        {
            Some(known) => known,
            None => files::new_place(&workspace)?,
        };
        // What has the old name goes, and only files of this link lie here.
        empty(&at);
        fs::create_dir_all(&at)?;
        fs::write(at.join(file_name(&name, "svg")), code.svg())?;
        fs::write(at.join(file_name(&name, "png")), png(&code)?)?;
        anyhow::Ok(folder)
    });
    let folder = folder.await??;
    if had.as_ref() != Some(&folder) {
        let (place, lies) = (row.place.to_string(), folder.clone());
        let note = move |row: &mut WhatsAppLink| {
            row.content.insert(FOLDER.to_string(), lies.into());
        };
        let noted = work
            .db
            .change_whatsapp_row(WhatsAppBy::Blank, &[&place], note);
        noted.await?;
    }
    Ok(folder)
}

/// Removes the files of a link that is gone.
pub(super) fn remove(work: &Work, row: &WhatsAppLink) {
    let at = work
        .shared
        .folder()
        .zip(folder_of(row))
        .and_then(|(workspace, folder)| path_in(workspace, folder));
    if let Some(at) = at {
        empty(&at);
        // It stays when something else lies in it.
        let _ = fs::remove_dir(at);
    }
}

fn folder_of(row: &WhatsAppLink) -> Option<&str> {
    let folder = row.content.get(FOLDER)?.as_str()?;
    folder.starts_with("whatsapp/").then_some(folder)
}

/// Removes the codes in a folder.
fn empty(folder: &Path) {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    for file in files.map(|file| file.path()) {
        let ending = file.extension().and_then(|ending| ending.to_str());
        if matches!(ending, Some("png" | "svg")) {
            let _ = fs::remove_file(file);
        }
    }
}

fn png(code: &QrCode) -> anyhow::Result<Vec<u8>> {
    let (side, pixels) = code.picture(PIXELS);
    let picture = GrayImage::from_raw(side, side, pixels).context("a picture of its own size")?;
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageLuma8(picture).write_to(&mut png, ImageFormat::Png)?;
    Ok(png.into_inner())
}

/// The most letters of a link's name that the name of its file has.
const MOST_LETTERS: usize = 60;

/// The name of a link as the name of a file on any computer.
fn file_name(name: &str, ending: &str) -> String {
    let fits = |letter: char| match letter {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        letter if letter.is_control() => '-',
        letter => letter,
    };
    let name: String = name.chars().take(MOST_LETTERS).map(fits).collect();
    let name = name.trim_matches(['.', ' ']);
    format!("{}.{ending}", if name.is_empty() { "link" } else { name })
}
