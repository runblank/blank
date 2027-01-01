//! The pictures of products. Meta fetches each from this machine, under a name made of what is
//! in it, so a new picture also has a new address.

use std::{io, path::Path, sync::Arc, time::UNIX_EPOCH};

use blank_core::file_field::path_in;
use blank_db::{Database, WhatsAppProductPicture};
use blank_whatsapp::catalog::is_on_the_web;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::{
    shared::Shared,
    whatsapp::{
        key, photo,
        profile::{keep_photo, kind_of},
    },
};

/// Under this path the door has the pictures.
const PATH: &str = "/pictures/";
const ENDING: &str = ".jpg";

/// The most bytes of a picture that is read.
const MOST_BYTES: u64 = 30 * 1000 * 1000;

/// How many pictures are made ready for Meta at the same moment.
static READY_AT_ONCE: Semaphore = Semaphore::const_new(2);

/// Where Meta reaches the pictures of this machine, or nothing when it doesn't reach it.
pub(super) fn address(shared: &Shared, account: &str) -> Option<String> {
    let told = key::read(shared.folder()?, account)?.address?;
    // It was told the address of the door, with two parts behind the machine's own.
    let (machine, _) = told.rsplit_once('/')?.0.rsplit_once('/')?;
    Some(format!("{machine}{}", PATH.trim_end_matches('/')))
}

/// The picture a row of the list names, which is a file of the workspace or an address on the
/// web. Nothing when it isn't there. What is known of the picture of this product is taken when
/// it is still the same.
pub(super) async fn named(
    shared: &Arc<Shared>,
    written: &str,
    known: Option<&WhatsAppProductPicture>,
) -> Option<WhatsAppProductPicture> {
    let folder = shared.folder()?;
    if is_on_the_web(written) {
        return of_web(shared, written, written, known).await;
    }
    let known = known.filter(|known| known.file == written);
    let path = path_in(folder, written)?;
    let Some(looks) = looks(&path) else {
        // Meta has it, also when the file is gone for a while.
        return known.cloned();
    };
    if let Some(known) = known.filter(|known| known.looks == looks) {
        return Some(known.clone());
    }
    let name = tokio::task::spawn_blocking(move || name(&path)).await;
    Some(WhatsAppProductPicture {
        file: written.to_string(),
        looks,
        name: name.ok()?.ok()?,
    })
}

/// A picture on the web, with a copy of it here for the screens. It is the same as long as `looks`
/// is.
pub(super) async fn of_web(
    shared: &Arc<Shared>,
    address: &str,
    looks: &str,
    known: Option<&WhatsAppProductPicture>,
) -> Option<WhatsAppProductPicture> {
    if let Some(known) = known.filter(|known| known.looks == looks) {
        return Some(known.clone());
    }
    let most = usize::try_from(MOST_BYTES).ok()?;
    let bytes = shared.whatsapp.meta.fetch(address, most).await?;
    let folder = shared.folder()?;
    // Meta fetches the others from there by itself, and takes only these two kinds.
    let as_it_is = kind_of(&bytes).is_some();
    let bytes = match as_it_is {
        true => bytes,
        false => tokio::task::spawn_blocking(|| photo::fit_in_catalog(bytes))
            .await
            .ok()??,
    };
    let file = keep_photo(folder, "product", &bytes).ok()?.path?;
    Some(WhatsAppProductPicture {
        name: match as_it_is {
            true => address.to_string(),
            false => name(&path_in(folder, &file)?).ok()?,
        },
        file,
        looks: looks.to_string(),
    })
}

/// What tells that a file is still the same: its size and when it was written.
fn looks(path: &Path) -> Option<String> {
    let about = std::fs::metadata(path)
        .ok()
        .filter(|about| about.is_file())?;
    let written = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    (about.len() <= MOST_BYTES).then(|| format!("{}-{}", about.len(), written.as_millis()))
}

fn name(path: &Path) -> io::Result<String> {
    let bytes = Sha256::digest(std::fs::read(path)?);
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The picture that lies at a path of the door, as Meta takes it. Nothing when there is none.
pub(in crate::whatsapp) async fn at_door(shared: &Shared, path: &str) -> Option<Vec<u8>> {
    let name = path.strip_prefix(PATH)?.strip_suffix(ENDING)?;
    let is_name = name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
    let db = shared.database().filter(|_| is_name)?;
    let file = db.whatsapp_product_picture(name).await.ok()??;
    ready(shared, &file).await
}

/// A picture for the screens, as customers see it. Nothing when this person sees no product
/// with it: a list can name any file, and not everybody may open each.
pub(in crate::whatsapp) async fn on_screen(
    shared: &Shared,
    db: &Database,
    file: &str,
) -> anyhow::Result<Option<Vec<u8>>> {
    Ok(match db.whatsapp_is_product_picture(file).await? {
        true => ready(shared, file).await,
        false => None,
    })
}

/// A file of the files folder as Meta takes a picture. Nothing when it is no picture.
async fn ready(shared: &Shared, file: &str) -> Option<Vec<u8>> {
    let path = path_in(shared.folder()?, file)?;
    let _place = READY_AT_ONCE.acquire().await.ok()?;
    let ready = tokio::task::spawn_blocking(move || {
        looks(&path)?;
        photo::fit_in_catalog(std::fs::read(&path).ok()?)
    });
    ready.await.ok()?
}
