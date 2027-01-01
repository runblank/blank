//! When customers were asked whether the business may call them.

use blank_db::{Database, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppTemplate};
use blank_whatsapp::{ButtonKind, Template};
use serde_json::Value;

use super::moment;

const DAY: i64 = 24 * 60 * 60;

/// When Meta lets the business ask them once more: a day after the last time, and a week after
/// the one before.
pub(in crate::whatsapp) fn ask_again_at(chat: &WhatsAppChat) -> Option<i64> {
    let after_a_day = chat.asked_to_call_at? + DAY;
    let after_a_week = chat.asked_to_call_before.map(|at| at + 7 * DAY);
    Some(after_a_week.map_or(after_a_day, |at| at.max(after_a_day)))
}

/// Keeps that Meta took a message that asks them.
pub(in crate::whatsapp) async fn asked(
    db: &Database,
    message: &WhatsAppMessage,
) -> anyhow::Result<()> {
    let asks = match (&message.template, &message.language) {
        _ if message.kind == "call_permission" => true,
        (Some(name), Some(language)) => {
            let key = [name.as_str(), language.as_str()];
            let row = db.whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Blank, &key);
            row.await?.is_some_and(|row| carries_question(&row))
        }
        _ => false,
    };
    if !asks {
        return Ok(());
    }
    let now = moment();
    let changed =
        db.change_whatsapp_row::<WhatsAppChat>(WhatsAppBy::Blank, &[&message.chat], move |chat| {
            chat.asked_to_call_before = chat.asked_to_call_at;
            chat.asked_to_call_at = Some(now);
        });
    changed.await.map(drop)
}

/// Whether a template asks whether the business may call.
pub(in crate::whatsapp) fn carries_question(row: &WhatsAppTemplate) -> bool {
    let template = serde_json::from_value::<Template>(Value::Object(row.content.0.clone()));
    let asks = |template: Template| {
        let mut buttons = template.buttons.into_iter();
        buttons.any(|button| button.kind == ButtonKind::CallPermission)
    };
    template.is_ok_and(asks)
}
