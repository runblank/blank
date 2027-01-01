//! What the server says of chats and messages, put as the list and the chat show it.

use blank_protocol::whatsapp::{self as server, CallKind, MessageState};
use blank_ui::icons;
use blank_whatsapp::{Content, failures::NOT_DELIVERED};
use gpui::SharedString;

use super::{
    ChatLine, ChatMessage, Head, LastLine, Lock, Quoted, Reached, Way, Wrong, in_short::in_short,
};
use crate::whatsapp::{
    parts::{NoticeSign, Trouble, When, when::length, written_phone},
    payments::order::OrderNow,
};

/// How long after somebody wrote they can be written to.
const DAY: i64 = 24 * 60 * 60;

/// How somebody can be reached: their phone number, or their username when they show that
/// instead.
pub fn reached(phone: Option<&str>, username: Option<&str>) -> SharedString {
    match (phone, username) {
        (Some(phone), _) => written_phone(phone).into(),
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
            None if found.is_group => LastLine::Theirs("Nobody has written yet".into()),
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

/// What the list and the chat say of a message that never left Blank.
const NOT_SENT: &str = "Not sent";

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
            state: Some(MessageState::Failed),
            never_left,
            ..
        } => {
            let words = if *never_left { NOT_SENT } else { NOT_DELIVERED };
            LastLine::Wrong(icons::CIRCLE_ALERT, words.into())
        }
        server::LastLine::Message { content, .. } => LastLine::Ours(in_short(content)),
        server::LastLine::Call { kind, seconds, .. } => match kind {
            CallKind::Missed | CallKind::Voicemail => {
                LastLine::Wrong(icons::PHONE_MISSED, "Missed call".into())
            }
            CallKind::NoAnswer => LastLine::Other(icons::PHONE_OUTGOING, "No answer".into()),
            CallKind::Incoming => LastLine::Other(icons::PHONE_INCOMING, call(*seconds)),
            CallKind::Outgoing => LastLine::Other(icons::PHONE_OUTGOING, call(*seconds)),
        },
        server::LastLine::Paid { amount } => LastLine::Theirs(format!("Paid {amount}").into()),
    }
}

fn call(seconds: u32) -> SharedString {
    match seconds {
        0 => "Call".into(),
        seconds => format!("Call, {}", length(u64::from(seconds))).into(),
    }
}

/// One message for the chat with `person`, or for the group of this name, as it stands `now`.
pub fn message(found: server::Message, person: &str, group: bool, now: i64) -> ChatMessage {
    let mine = !found.from_customer;
    let who = found.by.clone().filter(|_| group && !mine);
    let members = (group && mine).then(|| Reached {
        read: names(&found.read_by),
        delivered: names(&found.delivered_to),
    });
    let wrong = wrong(&found, now);
    let by = match (mine, found.campaign, &found.by) {
        (false, _, _) => SharedString::default(),
        (true, Some(campaign), _) => campaign.into(),
        (true, None, by) => by.clone().unwrap_or_default().into(),
    };
    let quoted = found.answers.map(|answered| {
        let who = match (answered.from_customer, answered.by) {
            (false, _) => "You".into(),
            (true, by) => by.unwrap_or_else(|| person.to_string()).into(),
        };
        let content = answered.content.as_deref();
        Quoted {
            who,
            words: content.map(in_short).unwrap_or_default(),
            list: matches!(content, Some(Content::List { .. })),
        }
    });
    let reached = match found.state {
        // Meta has it, and looks at its template before it goes on.
        Some(MessageState::Held) if wrong.is_none() => Some(MessageState::Accepted),
        state => state,
    };
    let came =
        |state| reached.is_some_and(|reached| reached >= state && reached <= MessageState::Read);
    let way = Way {
        sent: came(MessageState::Accepted).then_some(found.at),
        delivered: came(MessageState::Delivered).then(|| found.delivered_at.unwrap_or(found.at)),
        read: came(MessageState::Read).then(|| found.read_at.unwrap_or(found.at)),
        played: found.played_at,
        wrong,
    };
    let of_products = matches!(
        found.content,
        Content::Products { .. } | Content::ProductCards { .. }
    );
    let order = match &found.content {
        // Nothing stands at the workspace before the message is on its way.
        Content::Payment(_) if found.payment.is_none() => Some(OrderNow::waiting(found.at)),
        _ => found.payment.map(OrderNow::from),
    };
    let went_out = reached.is_some_and(|state| state <= MessageState::Read);
    let note = found
        .why
        .filter(|_| of_products && went_out && way.wrong.is_none());
    ChatMessage {
        id: found.id.into(),
        mine,
        who: who.unwrap_or_default().into(),
        by,
        at: found.at,
        edited: found.edited_at.is_some(),
        content: found.content,
        transcript: found.transcript.map(Into::into),
        quoted,
        reactions: found.reactions,
        call_answer: None,
        order,
        page: found.page,
        note: note.map(Into::into),
        way,
        reached: members,
    }
}

fn names(people: &[String]) -> SharedString {
    match people.is_empty() {
        true => "Nobody yet".into(),
        false => people.join(", ").into(),
    }
}

/// Why a message did not arrive, and whether it can be sent once more.
fn wrong(found: &server::Message, now: i64) -> Option<Wrong> {
    let held = match found.state {
        Some(MessageState::Failed) => false,
        Some(MessageState::Held) => true,
        _ => return None,
    };
    // What never left Blank has neither words nor a number of Meta's for what went wrong.
    let why = match (&found.why, found.error) {
        (Some(why), _) => why.as_str(),
        (None, Some(_)) => NOT_DELIVERED,
        (None, None) if held => return None,
        (None, None) => {
            return Some(Wrong {
                words: NOT_SENT.into(),
                again: Some("Try again".into()),
                later: None,
                never_left: true,
            });
        }
    };
    let too_early = found.try_again_at.filter(|from| *from > now);
    let can_again = found.try_again_at.is_some() && too_early.is_none();
    Some(Wrong {
        words: why.to_string().into(),
        again: can_again.then(|| "Send again".into()),
        later: too_early.map(try_again),
        never_left: false,
    })
}

/// Since when an offer that Meta held back can be sent again.
pub fn try_again(from: i64) -> SharedString {
    let from = When::at(from).full_date_and_time();
    format!("Meta asks for 24 hours between tries. You can send again on {from}.").into()
}

/// The top of a chat. `can_call` says whether Blank can call from its number.
pub fn head(chat: &server::Chat, can_call: bool, now: i64) -> Head {
    let reached = reached(chat.phone.as_deref(), chat.username.as_deref());
    let (name, phone) = if chat.person.is_empty() {
        (reached, SharedString::default())
    } else {
        (chat.person.clone().into(), reached)
    };
    Head {
        name,
        phone,
        number: chat.number.clone().into(),
        can_call: can_call && !chat.is_group,
        group: None,
        has_menu: !chat.is_group,
        blocked: chat.blocked_at.is_some(),
        wrote_lately: chat.customer_wrote_at.is_some_and(|at| now - at < DAY),
        wrote_ever: chat.customer_wrote_at.is_some(),
    }
}

/// What is wrong at Meta or with the number, in the place of the box for writing.
pub fn trouble_lock(trouble: &Trouble) -> Lock {
    Lock {
        words: trouble.words.clone().into(),
        sign: NoticeSign::Alert,
        button: trouble.help.as_ref().map(|help| help.name().into()),
    }
}

/// What keeps a chat from being written in until somebody here does something about it.
pub fn lock(chat: &server::Chat) -> Option<Lock> {
    let on = |at: i64| When::at(at).full_date_and_time();
    if let Some(at) = chat.blocked_at {
        return Some(Lock {
            words: format!(
                "You blocked them on {}. They can't message or call {}.",
                on(at),
                chat.number
            )
            .into(),
            sign: NoticeSign::Ban,
            button: Some("Unblock".into()),
        });
    }
    chat.code_changed_at.map(|at| Lock {
        words: format!(
            "The security code for this chat changed on {}. Someone else may be using this \
             number now. Meta holds your messages until you confirm who it is.",
            on(at)
        )
        .into(),
        sign: NoticeSign::Alert,
        button: Some("It's the same person".into()),
    })
}
