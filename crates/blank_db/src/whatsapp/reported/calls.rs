//! What Meta reports about a call. It tells it late, twice and in any order.

use super::chat_with;
use crate::Database;
use crate::whatsapp::kept::{add_many, by_meta_id, save};
use crate::whatsapp::{WhatsAppBy, WhatsAppCall, WhatsAppChat, write};

/// A call as it is now that Meta told something about it.
#[derive(Clone, PartialEq)]
pub struct WhatsAppCalled {
    pub call: WhatsAppCall,
    /// Something about it is different than before.
    pub changed: bool,
}

impl Database {
    /// Finds a call by Meta's id of it and lets `change` put in what Meta tells. One that isn't
    /// there yet is made in the chat with `who` and has no id while `change` runs. Gives nothing
    /// when it isn't there and nobody says whose it is.
    pub fn whatsapp_call_came(
        &self,
        meta_id: &str,
        who: Option<WhatsAppChat>,
        change: impl FnOnce(&mut WhatsAppCall) + Send + 'static,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppCalled>>> + Send + 'static {
        let (db, meta_id) = (self.clone(), meta_id.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                if let Some(before) = by_meta_id::<WhatsAppCall>(&mut *conn, &meta_id, true).await?
                {
                    let mut call = before.clone();
                    change(&mut call);
                    let key = std::slice::from_ref(&before.id);
                    save(&mut *conn, key, &before, &call).await?;
                    let changed = call != before;
                    return Ok(Some(WhatsAppCalled { call, changed }));
                }
                let Some(who) = who else {
                    return Ok(None);
                };
                let mut call = WhatsAppCall {
                    meta_id: Some(meta_id),
                    number: who.number.clone(),
                    ..WhatsAppCall::default()
                };
                change(&mut call);
                let Some(chat) = chat_with(&mut *conn, &who).await? else {
                    return Ok(None);
                };
                call.chat = chat.id;
                let added = add_many(&mut *conn, std::slice::from_ref(&call), false).await?;
                let called = |call| WhatsAppCalled {
                    call,
                    changed: true,
                };
                Ok(added.into_iter().next().map(called))
            })
            .await
        })
    }
}
