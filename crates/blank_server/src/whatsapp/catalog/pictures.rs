//! The pictures of products. Meta fetches each from this machine, under a name made of what is
//! in it, so a new picture also has a new address.

use std::{path::Path, time::UNIX_EPOCH};

use blank_core::file_field::path_in;
use tokio::sync::Semaphore;

use crate::{shared::Shared, whatsapp::photo};

/// Under this path the door has the pictures.
const PATH: &str = "/pictures/";
const ENDING: &str = ".jpg";

/// The most bytes of a picture that is read.
const MOST_BYTES: u64 = 30 * 1000 * 1000;

/// How many pictures are made ready for Meta at the same moment.
static READY_AT_ONCE: Semaphore = Semaphore::const_new(2);

/// What tells that a file is still the same: its size and when it was written.
fn looks(path: &Path) -> Option<String> {
    let about = std::fs::metadata(path)
        .ok()
        .filter(|about| about.is_file())?;
    let written = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    (about.len() <= MOST_BYTES).then(|| format!("{}-{}", about.len(), written.as_millis()))
}

/// The picture that lies at a path of the door, as Meta takes it. Nothing when there is none.
pub(in crate::whatsapp) async fn at_door(shared: &Shared, path: &str) -> Option<Vec<u8>> {
    let name = path.strip_prefix(PATH)?.strip_suffix(ENDING)?;
    let is_name = name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit());
    let db = shared.database().filter(|_| is_name)?;
    let file = db.whatsapp_product_picture(name).await.ok()??;
    let path = path_in(shared.folder()?, &file)?;
    let _place = READY_AT_ONCE.acquire().await.ok()?;
    let ready = tokio::task::spawn_blocking(move || {
        looks(&path)?;
        photo::fit_in_catalog(std::fs::read(&path).ok()?)
    });
    ready.await.ok()?
}
