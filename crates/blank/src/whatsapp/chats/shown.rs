//! What the server says of chats and messages, put as the list and the chat show it.

use blank_protocol::whatsapp::{self as server, CallKind, MessageState};
use blank_ui::icons;
use gpui::SharedString;

use super::{ChatLine, LastLine, in_short::in_short};
use crate::whatsapp::parts::when::length;

/// How somebody can be reached: their phone number, or their username when they show that
/// instead.
pub fn reached(phone: Option<&str>, username: Option<&str>) -> SharedString {
    match (phone, username) {
        (Some(phone), _) => phone.to_string().into(),
        (None, Some(name)) => format!("@{}", name.trim_start_matches('@')).into(),
        (None, None) => SharedString::default(),
    }
}

/// One chat for the list.
pub fn chat_line(found: server::ChatLine) -> ChatLine {
    let last = if found.blocked {
        LastLine::Other(icons::BAN, "Blocked".into())
    } else {
        match &found.last {
            Some(last) => last_line(last),
            None => LastLine::Theirs(SharedString::default()),
        }
    };
    let name = if found.person.is_empty() {
        reached(found.phone.as_deref(), found.username.as_deref())
    } else {
        found.person.into()
    };
    ChatLine {
        id: found.id.into(),
        name,
        number: found.number.into(),
        at: Some(found.at),
        last,
        waiting: found.waiting,
        group: found.is_group,
    }
}

fn last_line(last: &server::LastLine) -> LastLine {
    match last {
        server::LastLine::Message {
            from_customer: true,
            by,
            content,
            ..
        } => {
            let words = in_short(content);
            match by.as_deref().and_then(|by| by.split_whitespace().next()) {
                Some(first_name) => LastLine::Theirs(format!("{first_name}: {words}").into()),
                None => LastLine::Theirs(words),
            }
        }
        server::LastLine::Message {
            state: Some(MessageState::Failed | MessageState::Held),
            ..
        } => LastLine::Wrong(icons::CIRCLE_ALERT, "Not delivered".into()),
        server::LastLine::Message { content, .. } => LastLine::Ours(in_short(content)),
        server::LastLine::Call { kind, seconds, .. } => match kind {
            CallKind::Missed | CallKind::Voicemail => {
                LastLine::Wrong(icons::PHONE_MISSED, "Missed call".into())
            }
            CallKind::NoAnswer => LastLine::Other(icons::PHONE_OUTGOING, "No answer".into()),
            CallKind::Incoming => LastLine::Other(icons::PHONE_INCOMING, call(*seconds)),
            CallKind::Outgoing => LastLine::Other(icons::PHONE_OUTGOING, call(*seconds)),
        },
    }
}

fn call(seconds: u32) -> SharedString {
    format!("Call, {}", length(u64::from(seconds))).into()
}
