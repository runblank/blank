//! Handing a message to Meta when it is its turn, and keeping what Meta said.

use blank_db::{Database, WhatsAppBy, WhatsAppChat, WhatsAppNumber};
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::meta::{Meta, MetaError};
use crate::shared::Shared;

/// Asks Meta to send something from a number.
pub(super) async fn post(
    shared: &Shared,
    number: &WhatsAppNumber,
    body: &Value,
) -> Result<Value, MetaError> {
    let (Some(account), Some(number)) = (&number.account_id, &number.meta_id) else {
        return Err(MetaError::NoKey);
    };
    Meta::of(shared, account)?
        .ask(Method::POST, &format!("{number}/messages"), body)
        .await
}

/// The beginning of everything that goes to a chat: to whom. `None` when Meta has no name
/// for them.
pub(super) fn to(chat: &WhatsAppChat) -> Option<Map<String, Value>> {
    let mut body = Map::new();
    body.insert("messaging_product".into(), "whatsapp".into());
    let kind = if chat.is_group { "group" } else { "individual" };
    body.insert("recipient_type".into(), kind.into());
    match (&chat.phone, &chat.meta_id) {
        (Some(phone), _) if !chat.is_group => body.insert("to".into(), phone.clone().into()),
        (_, Some(id)) if chat.is_group => body.insert("to".into(), id.clone().into()),
        // Somebody with only a username is known to Meta by an id.
        (None, Some(id)) => body.insert("recipient".into(), id.clone().into()),
        _ => return None,
    };
    Some(body)
}

/// Tells Meta that somebody read a customer's message, which is how the customer sees it.
/// Nobody waits for it, and nothing is lost when Meta isn't reached.
pub(super) async fn read(shared: &Shared, db: &Database, chat: &str, newest: &str) {
    let by = WhatsAppBy::Person;
    let Ok(Some(chat)) = db.whatsapp_row::<WhatsAppChat>(by, &[chat]).await else {
        return;
    };
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&chat.number]).await;
    if let Ok(Some(number)) = number {
        let product = "whatsapp";
        let said = json!({ "messaging_product": product, "status": "read", "message_id": newest });
        post(shared, &number, &said).await.ok();
    }
}
