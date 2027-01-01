//! What customers see when they open a number of the business in WhatsApp, and what else
//! `save_number` sets for it. Meta keeps the profile, and Blank has a copy for the screens.

use std::{path::Path, sync::Arc};

use blank_core::file_field::{FILES_FOLDER, path_in};
use blank_db::{WhatsAppBy, WhatsAppNumber};
use blank_protocol::whatsapp::{Part, Profile};
use blank_whatsapp::{FileRef, ProfileAtMeta};
use rand::{RngExt, distr::Alphanumeric};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{
    meta::{Meta, MetaError},
    news,
};
use crate::shared::Shared;

/// The most bytes a photo may have.
const MOST_PHOTO_BYTES: usize = 5 * 1024 * 1024;

/// Under this word stands where at Meta the photo came from.
const PHOTO_FROM: &str = "photo_from";

/// The profile of a number as Blank has it.
pub(super) fn known(number: &WhatsAppNumber) -> Profile {
    let kept = Value::Object(number.profile.0.clone());
    serde_json::from_value(kept).unwrap_or_default()
}

/// Reads the profile of a number at Meta, with its photo, and keeps it.
pub(super) async fn look(shared: Arc<Shared>, number: WhatsAppNumber) {
    match read(&shared, &number).await {
        Ok(()) => news::changed(&shared, &[Part::Number], None),
        Err(error) => {
            shared
                .whatsapp
                .missed("a business profile was not read", &error);
        }
    }
}

async fn read(shared: &Shared, number: &WhatsAppNumber) -> anyhow::Result<()> {
    let (Some(account), Some(id), Some(db), Some(folder)) = (
        &number.account_id,
        &number.meta_id,
        shared.database(),
        shared.folder(),
    ) else {
        return Ok(());
    };
    let no = |_: MetaError| anyhow::anyhow!("Meta did not say what is in it");
    let meta = Meta::of(shared, account).map_err(no)?;
    let path = format!("{id}/whatsapp_business_profile");
    let with = json!({ "fields": ProfileAtMeta::FIELDS });
    let said = meta.ask(Method::GET, &path, &with).await.map_err(no)?;
    let Some(found) = ProfileAtMeta::read(&said) else {
        return Ok(());
    };
    // What follows the question mark is new each time.
    let from = (found.photo.as_deref()).map(|photo| photo.split('?').next().unwrap_or(photo));
    let had = number.profile.get(PHOTO_FROM).and_then(Value::as_str);
    let (mut photo, mut from) = (known(number).photo, from);
    if from.is_none() {
        photo = None;
    } else if let Some(address) = found.photo.as_deref().filter(|_| from != had) {
        let bytes = shared.whatsapp.meta.fetch(address, MOST_PHOTO_BYTES).await;
        if let Some(bytes) = bytes {
            photo = Some(keep_photo(folder, "photo", &bytes)?);
        } else {
            // The one from before stays, and is still not the one Meta has.
            from = had;
            let why = anyhow::anyhow!("Meta did not give it");
            shared.whatsapp.missed("a photo was not read", &why);
        }
    }
    let from = photo.is_some().then(|| from.map(str::to_string)).flatten();
    let changed =
        db.change_whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Blank, &[&number.name], move |row| {
            put(&mut row.profile, &found, photo, from);
        });
    changed.await?;
    Ok(())
}

/// Puts what Meta has into the copy, and leaves what it says elsewhere, such as the name.
pub(super) fn put(
    kept: &mut Map<String, Value>,
    at_meta: &ProfileAtMeta,
    photo: Option<FileRef>,
    from: Option<String>,
) {
    let fields = json!({
        "category": at_meta.category,
        "about": at_meta.about,
        "description": at_meta.description,
        "address": at_meta.address,
        "email": at_meta.email,
        "websites": at_meta.websites,
        "photo": photo,
        PHOTO_FROM: from,
    });
    if let Value::Object(fields) = fields {
        kept.extend(fields.into_iter().filter(|(_, value)| !value.is_null()));
    }
    for (name, gone) in [("photo", photo.is_none()), (PHOTO_FROM, from.is_none())] {
        if gone {
            kept.remove(name);
        }
    }
}

/// What kind of picture this is, and how the name of its file ends.
pub(super) fn kind_of(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some(("image/jpeg", "jpg")),
        [0x89, b'P', b'N', b'G', ..] => Some(("image/png", "png")),
        _ => None,
    }
}

/// Keeps a photo with the other files of the workspace.
pub(super) fn keep_photo(folder: &Path, name: &str, bytes: &[u8]) -> anyhow::Result<FileRef> {
    let (mime, ending) = kind_of(bytes).ok_or_else(|| anyhow::anyhow!("it is no picture"))?;
    let random: String = rand::rng()
        .sample_iter(Alphanumeric)
        .take(12)
        .map(char::from)
        .collect();
    let name = match name.rsplit_once('.') {
        Some(_) => name.to_string(),
        None => format!("{name}.{ending}"),
    };
    let path = format!("whatsapp/{random}/{name}");
    let place = path_in(folder, &path).ok_or_else(|| anyhow::anyhow!("its name is no name"))?;
    std::fs::create_dir_all(folder.join(FILES_FOLDER).join("whatsapp").join(&random))?;
    std::fs::write(place, bytes)?;
    Ok(FileRef {
        path: Some(path),
        name,
        mime: mime.to_string(),
        size: bytes.len() as u64,
        ..FileRef::default()
    })
}
