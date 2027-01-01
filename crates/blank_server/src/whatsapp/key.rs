//! The key Meta gave the business for its WhatsApp account, kept in a private file in the
//! workspace's own folder. It is never in the database and never printed.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// The folder, under the workspace's own folder, where the keys live.
const FOLDER: &str = "whatsapp";

/// The key of one account. It has no `Debug`, so that it is never printed by accident.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Key {
    pub(super) token: String,
    /// The six digits each number was registered with, by Meta's id of the number.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) pins: BTreeMap<String, String>,
    /// The numbers, by Meta's id, that Blank took out at Meta to change something and that have
    /// to be registered again.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(super) out: BTreeSet<String>,
    /// Where Meta was told to send what happens in the chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) address: Option<String>,
}

/// The file the key of this account lives in, or `None` when its id can't name a file.
fn path(state_dir: &Path, account: &str) -> Option<PathBuf> {
    let safe = !account.is_empty() && account.chars().all(|ch| ch.is_ascii_alphanumeric());
    safe.then(|| state_dir.join(FOLDER).join(format!("{account}.json")))
}

fn bad_account() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad account id")
}

/// Changes what is kept of this account, or begins keeping it.
pub(super) fn change(
    state_dir: &Path,
    account: &str,
    change: impl FnOnce(&mut Key),
) -> std::io::Result<()> {
    let path = path(state_dir, account).ok_or_else(bad_account)?;
    let mut key = read(state_dir, account).unwrap_or_default();
    change(&mut key);
    let bytes = serde_json::to_vec(&key).map_err(std::io::Error::other)?;
    crate::private_file::write(&path, &bytes)
}

/// Reads the key of this account, or `None` when none is kept or it can't be read.
pub(super) fn read(state_dir: &Path, account: &str) -> Option<Key> {
    let text = match std::fs::read_to_string(path(state_dir, account)?) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            tracing::warn!("the key of a WhatsApp account could not be read");
            return None;
        }
    };
    match serde_json::from_str::<Key>(&text) {
        Ok(key) if !key.token.is_empty() => Some(key),
        _ => {
            tracing::warn!("the key of a WhatsApp account could not be read");
            None
        }
    }
}

/// Forgets the key of this account and removes its file.
pub(super) fn forget(state_dir: &Path, account: &str) -> std::io::Result<()> {
    crate::private_file::remove(&path(state_dir, account).ok_or_else(bad_account)?)
}
