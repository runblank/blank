//! One person's mailbox secret, kept in a private file in the workspace's own folder.

use std::{io::Write, path::Path};

use serde::{Deserialize, Serialize};

/// The folder, under the workspace's own folder, where mail secrets live.
const MAIL_FOLDER: &str = "mail";

/// What a provider needs to sign in as one person. It has no `Debug`, so that the secret is
/// never printed by accident.
#[allow(dead_code)]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum MailSecret {
    /// A Gmail app password.
    Gmail { password: String },
    /// A Microsoft sign-in refresh token.
    Outlook { refresh: String },
}

#[allow(dead_code)]
impl MailSecret {
    /// Whether a secret the file held is worth keeping.
    fn is_set(&self) -> bool {
        match self {
            MailSecret::Gmail { password } => !password.is_empty(),
            MailSecret::Outlook { refresh } => !refresh.is_empty(),
        }
    }
}

/// The file `person`'s secret lives in, or `None` when the login cannot name a file
/// safely.
fn secret_path(state_dir: &Path, person: &str) -> Option<std::path::PathBuf> {
    let safe = !person.is_empty()
        && person
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    safe.then(|| state_dir.join(MAIL_FOLDER).join(format!("{person}.json")))
}

/// Keeps `secret` for `person`, whole and replaced in one step, in a file only its owner
/// can read from the start.
#[allow(dead_code)]
pub(crate) fn keep(state_dir: &Path, person: &str, secret: &MailSecret) -> std::io::Result<()> {
    let path = secret_path(state_dir, person)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad login"))?;
    let folder = path.parent().unwrap_or(state_dir);
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
    }
    let bytes = serde_json::to_vec(secret).map_err(std::io::Error::other)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("secret.json");
    let temp = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Reads `person`'s secret, or `None` when none is kept or it cannot be read. Nothing it
/// held is printed.
#[allow(dead_code)]
pub(crate) fn read(state_dir: &Path, person: &str) -> Option<MailSecret> {
    let path = secret_path(state_dir, person)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            tracing::warn!("the mail secret could not be read");
            return None;
        }
    };
    match serde_json::from_str::<MailSecret>(&text) {
        Ok(secret) if secret.is_set() => Some(secret),
        _ => {
            tracing::warn!("the mail secret could not be read");
            None
        }
    }
}

/// Forgets `person`'s secret and removes its file.
pub(crate) fn forget(state_dir: &Path, person: &str) -> std::io::Result<()> {
    let path = secret_path(state_dir, person)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad login"))?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
