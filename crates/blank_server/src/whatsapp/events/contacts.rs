//! The phone book of a number's phone.

use std::sync::Arc;

use blank_db::{Database, WhatsAppContact};
use blank_protocol::whatsapp::Part;
use blank_whatsapp::events::{Change, ContactCame};
use serde_json::Value;

use super::{Left, Why, number};
use crate::{shared::Shared, whatsapp::news};

/// Takes in the names of a change.
pub(super) async fn take(
    shared: &Arc<Shared>,
    db: &Database,
    change: &Change<'_>,
) -> anyhow::Result<Left> {
    let left = |why| Ok(vec![(change.whole.clone(), why)]);
    let (Some(id), Some(all)) = (change.number(), change.value()["state_sync"].as_array()) else {
        return left(Why::Unread);
    };
    let Some(number) = number(db, id).await? else {
        return left(Why::NotHere);
    };
    let (read, unread): (Vec<&Value>, Vec<&Value>) = all
        .iter()
        .partition(|entry| ContactCame::read(entry).is_some());
    let contacts = read.into_iter().filter_map(ContactCame::read);
    let contacts = contacts.map(|ContactCame { who, at }| WhatsAppContact {
        phone: who.phone,
        meta_id: who.id,
        name: who.name,
        at,
    });
    for chat in db
        .whatsapp_contacts_came(&number, contacts.collect())
        .await?
    {
        news::changed(shared, &[Part::Chats], Some(&chat));
    }
    if unread.is_empty() {
        return Ok(Vec::new());
    }
    let mut rest = change.whole.clone();
    rest["value"]["state_sync"] = unread.into_iter().cloned().collect();
    Ok(vec![(rest, Why::Unread)])
}
