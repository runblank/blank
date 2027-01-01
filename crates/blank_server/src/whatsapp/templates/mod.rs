//! Templates: Blank's copy of them, what Meta tells about them, and what a person or an agent
//! does with them.

use blank_db::{WhatsAppBy, WhatsAppTemplate};
use blank_whatsapp::Refusal;

use super::functions::{Work, broke};

pub(super) mod copy;
mod given;
pub(super) mod library;
mod now;
mod row;
pub(super) mod save;
pub(super) mod told;
mod written;

/// The template with this name and language, when the person sees one.
async fn find(
    work: &Work,
    name: &str,
    language: &str,
) -> Result<Option<WhatsAppTemplate>, Vec<Refusal>> {
    let by = WhatsAppBy::Person;
    let found = work.db.whatsapp_row(by, &[name, language]);
    found.await.map_err(broke)
}
