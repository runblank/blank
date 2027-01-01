//! The list of chats, what stands around one of them, and what was written in it.

use blank_db::{
    Database, WhatsAppBy, WhatsAppChat, WhatsAppChatLine, WhatsAppLine, WhatsAppMessage,
};
use blank_protocol::{
    Failure,
    whatsapp::{
        Chat, ChatLine, ChatOf, FromAd, LastLine, ListOf, Listed, MayCall, MessageState, Pinned,
    },
};
use blank_whatsapp::{Content, digits};
use serde::Deserialize;
use serde_json::Value;

use super::{calls, failed, find, listed, whole};

/// A part of the list of chats.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<ChatLine>, Failure> {
    let part = db.whatsapp_chats(find(asked)).await.map_err(failed)?;
    Ok(listed(part, chat_line))
}

fn chat_line(WhatsAppChatLine { chat, line }: WhatsAppChatLine) -> ChatLine {
    let last = line.map(|line| match line {
        WhatsAppLine::Message(message) => LastLine::Message {
            content: Box::new(content(&message)),
            state: state(&message),
            id: message.id,
            from_customer: message.from_customer,
            by: message.sent_by,
        },
        WhatsAppLine::Call(call) => LastLine::Call {
            kind: calls::kind(&call),
            seconds: calls::seconds(&call),
            id: call.id,
        },
    });
    ChatLine {
        id: chat.id,
        person: chat.person,
        phone: chat.phone,
        username: chat.username,
        number: chat.number,
        is_group: chat.is_group,
        unread: whole(chat.unread) as u32,
        waiting: chat.waiting,
        blocked: chat.blocked_at.is_some(),
        at: chat.last_at,
        last,
    }
}

/// What stands around one chat, or nothing when the person doesn't see one.
pub(in crate::whatsapp) async fn one(
    db: &Database,
    asked: ChatOf,
) -> Result<Option<Chat>, Failure> {
    let by = WhatsAppBy::Person;
    let chat = match asked {
        ChatOf::Id(id) => db.whatsapp_row::<WhatsAppChat>(by, &[&id]).await,
        // The owner's lists write phone numbers in many ways, a chat only in one.
        ChatOf::With { number, phone } => {
            let phone = format!("+{}", digits(&phone));
            db.whatsapp_chat_with(by, &number, &phone).await
        }
    };
    let Some(chat) = chat.map_err(failed)? else {
        return Ok(None);
    };
    let pinned = match chat.is_group {
        true => db.whatsapp_pinned(&chat.id).await.map_err(failed)?,
        false => Vec::new(),
    };
    let pinned = pinned.into_iter().map(|message| Pinned {
        content: content(&message),
        message: message.id,
        until: message.pinned_until.unwrap_or_default(),
    });
    Ok(Some(Chat {
        calls: may_call(&chat),
        ad: from_ad(&chat),
        pinned: pinned.collect(),
        id: chat.id,
        person: chat.person,
        phone: chat.phone,
        username: chat.username,
        number: chat.number,
        is_group: chat.is_group,
        waiting: chat.waiting,
        customer_wrote_at: chat.customer_wrote_at,
        can_write_until: chat.can_write_until,
        unanswered_calls: whole(chat.unanswered_calls) as u32,
        blocked_at: chat.blocked_at,
        code_changed_at: chat.code_changed_at,
        offers_stopped_at: chat.offers_stopped_at,
        read_as_offer_at: chat.read_as_offer_at,
        free_until: chat.free_until,
    }))
}

fn may_call(chat: &WhatsAppChat) -> MayCall {
    let now = crate::shared::unix_secs() as i64;
    match (chat.may_call_until, chat.asked_to_call_at) {
        (Some(i64::MAX), _) => MayCall::Always,
        (Some(until), _) if until > now => MayCall::Until { until },
        (_, Some(at)) => MayCall::Asked { at },
        _ => MayCall::No,
    }
}

fn from_ad(chat: &WhatsAppChat) -> Option<FromAd> {
    let mut ad = Value::Object(chat.ad.as_ref()?.0.clone());
    ad["at"] = chat.from_ad_at.unwrap_or_default().into();
    FromAd::deserialize(ad).ok()
}

/// What a message holds. What was taken back is no longer shown, and what Blank can't read
/// is shown as something Meta doesn't pass on.
pub(super) fn content(message: &WhatsAppMessage) -> Content {
    if message.deleted_at.is_some() {
        return Content::Deleted;
    }
    Content::deserialize(Value::Object(message.content.0.clone())).unwrap_or(Content::Unsupported)
}

fn state(message: &WhatsAppMessage) -> Option<MessageState> {
    Some(match message.state.as_deref()? {
        "accepted" => MessageState::Accepted,
        "delivered" => MessageState::Delivered,
        "read" => MessageState::Read,
        "held" => MessageState::Held,
        "failed" => MessageState::Failed,
        _ => MessageState::Sending,
    })
}
