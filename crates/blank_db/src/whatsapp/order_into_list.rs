//! Orders from the catalog as rows of one of the owner's lists.

use super::{WhatsAppBy, answer_person::phone_once, read};
use crate::{Database, edits::list_declaration};

impl Database {
    /// Whether a list can hold any number of orders of the same person.
    pub fn whatsapp_takes_orders(
        &self,
        list: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, list) = (self.clone(), list.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let Some(declared) = list_declaration(&mut *conn, &list).await? else {
                    return Ok(false);
                };
                Ok(declared.can_add && phone_once(conn, &declared).await?.is_none())
            })
            .await
        })
    }
}
