//! Who gets a campaign, who is left out, what it costs about and how many days it takes.

use blank_db::Database;
use blank_protocol::{Failure, whatsapp::AudienceList};

use crate::whatsapp::reading::failed;

/// The owner's lists with phone numbers.
pub(in crate::whatsapp) async fn lists(db: &Database) -> Result<Vec<AudienceList>, Failure> {
    let lists = db.whatsapp_phone_lists().await.map_err(failed)?;
    let lists = lists.into_iter().map(|list| AudienceList {
        list: list.id,
        name: list.name,
        phone: list.phone,
        people: list.people,
    });
    Ok(lists.collect())
}
