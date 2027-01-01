//! What Meta was asked to look at again. Meta doesn't tell Blank that, so the one who went
//! there from here counts.

use std::sync::Arc;

use blank_db::{Database, WhatsAppAccount, WhatsAppBy, WhatsAppChat};
use blank_protocol::{
    Failure, Nothing,
    whatsapp::{Part, ReviewAsked},
};

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{news, reading::failed},
};

/// Keeps that somebody went to Meta to ask for a review.
pub(in crate::whatsapp) async fn asked(
    shared: &Arc<Shared>,
    db: &Database,
    of: ReviewAsked,
) -> Result<Nothing, Failure> {
    let (by, now) = (WhatsAppBy::Person, Some(unix_secs() as i64));
    if let Some(chat) = of.chat {
        let asked = move |row: &mut WhatsAppChat| row.review_asked_at = now;
        let kept = db.change_whatsapp_row(by, &[&chat], asked).await;
        kept.map_err(failed)?;
        news::changed(shared, &[Part::Chats], Some(&chat));
    } else if let Some(account) = db.whatsapp_account(by).await.map_err(failed)? {
        let asked = move |row: &mut WhatsAppAccount| row.review_asked_at = now;
        let kept = db.change_whatsapp_row(by, &[&account.id], asked).await;
        kept.map_err(failed)?;
        news::changed(shared, &[Part::Standing], None);
    }
    Ok(Nothing {})
}
