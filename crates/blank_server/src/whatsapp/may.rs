//! Asks Postgres whether somebody may do something before Meta is told of it. Everything that
//! changes something at Meta for a person goes through here first: a refusal that comes only
//! when Blank keeps the change is too late.

use blank_db::{Database, WhatsAppRow};
use blank_whatsapp::Refusal;

use super::functions::{broke, not_allowed};

fn said(may: anyhow::Result<bool>) -> Result<(), Vec<Refusal>> {
    match may.map_err(broke)? {
        true => Ok(()),
        false => Err(not_allowed()),
    }
}

/// Goes on when the person may make this change to the row with this key.
pub(super) async fn change<T: WhatsAppRow + Clone>(
    db: &Database,
    key: &[&str],
    change: impl Fn(&mut T) + Send + Sync + 'static,
) -> Result<(), Vec<Refusal>> {
    let key = key.iter().map(|part| part.to_string()).collect();
    change_all(db, vec![key], change).await
}

/// Goes on when the person may make this change to all of the rows with these keys.
pub(super) async fn change_all<T: WhatsAppRow + Clone>(
    db: &Database,
    keys: Vec<Vec<String>>,
    change: impl Fn(&mut T) + Send + Sync + 'static,
) -> Result<(), Vec<Refusal>> {
    said(db.whatsapp_may_change(keys, change).await)
}

/// Goes on when the person may add this row.
pub(super) async fn add<T: WhatsAppRow>(db: &Database, row: T) -> Result<(), Vec<Refusal>> {
    said(db.whatsapp_may_add(row).await)
}

/// Goes on when the person may take out all of the rows with these keys.
pub(super) async fn remove<T: WhatsAppRow>(
    db: &Database,
    keys: Vec<Vec<String>>,
) -> Result<(), Vec<Refusal>> {
    said(db.whatsapp_may_remove::<T>(keys).await)
}
