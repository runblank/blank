//! Files of messages at Meta. Each goes up once, when the first message with it is sent, and
//! Meta's id of it is kept as long as Meta keeps the file.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, PoisonError},
};

use blank_core::file_field::path_in;
use blank_db::{Database, WhatsAppNumber};
use blank_whatsapp::FileRef;

use super::{
    files,
    meta::{Meta, MetaError},
};
use crate::shared::Shared;

/// The files that go up now, so that a campaign's picture doesn't go up for each person.
#[derive(Default)]
pub(super) struct Uploads(Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl Uploads {
    /// What to hold while this file goes up. What nobody holds any more is forgotten.
    fn of(&self, file: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, held| Arc::strong_count(held) > 1);
        all.entry(file.to_string()).or_default().clone()
    }
}

/// Meta's ids of files, by where each lies in the files folder.
#[derive(Default)]
pub(super) struct AtMeta {
    pub(super) ids: BTreeMap<String, String>,
    /// The ones that went up before, which Meta may have dropped since.
    pub(super) from_before: Vec<String>,
}

/// Finds Meta's ids of these files, and hands over the ones that Meta doesn't have.
pub(super) async fn at_meta(
    shared: &Shared,
    db: &Database,
    number: &WhatsAppNumber,
    files: &[&FileRef],
) -> Result<AtMeta, MetaError> {
    let Some(of_number) = &number.meta_id else {
        return Err(MetaError::NoKey);
    };
    let mut found = AtMeta::default();
    for file in files {
        let Some(path) = &file.path else {
            continue;
        };
        if found.ids.contains_key(path) {
            continue;
        }
        let held = shared.whatsapp.uploads.of(&format!("{of_number} {path}"));
        let _alone = held.lock().await;
        let known = db.whatsapp_uploads(of_number, vec![path.clone()]).await;
        let known = known.map_err(lost)?.remove(path);
        let id = match known {
            Some(id) => {
                found.from_before.push(path.clone());
                id
            }
            None => {
                let id = hand_over(shared, number, of_number, file, path).await?;
                let kept = db.whatsapp_uploaded(of_number, path, &id).await;
                kept.map_err(lost)?;
                id
            }
        };
        found.ids.insert(path.clone(), id);
    }
    Ok(found)
}

async fn hand_over(
    shared: &Shared,
    number: &WhatsAppNumber,
    of_number: &str,
    file: &FileRef,
    path: &str,
) -> Result<String, MetaError> {
    let account = number.account_id.as_deref().ok_or(MetaError::NoKey)?;
    let folder = shared.folder().ok_or(MetaError::NotReached)?;
    let at = path_in(folder, path).ok_or(MetaError::NotReached)?;
    let mime = match file.mime.is_empty() {
        true => files::mime(&file.name).unwrap_or_default(),
        false => &file.mime,
    };
    let meta = Meta::of(shared, account)?;
    meta.upload(of_number, &at, (&file.name, mime), None).await
}

/// Without the database nothing goes out, and the message can be tried again.
pub(super) fn lost(error: anyhow::Error) -> MetaError {
    tracing::warn!(reason = %format!("{error:#}"), "a WhatsApp message could not be put together");
    MetaError::NotReached
}
