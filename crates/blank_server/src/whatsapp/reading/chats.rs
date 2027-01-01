//! The list of chats, what stands around one of them, and what was written in it.

use std::collections::HashMap;

use blank_db::{
    Database, WhatsAppBy, WhatsAppCall, WhatsAppChat, WhatsAppChatLine, WhatsAppLine,
    WhatsAppMessage, WhatsAppNumber, WhatsAppPage, WhatsAppPlace, WhatsAppRecord,
    WhatsAppRecordValue,
};
use blank_protocol::{
    Failure,
    whatsapp::{
        Call, Chat, ChatLine, ChatOf, FromAd, LastLine, Line, ListOf, Listed, MayCall, Message,
        MessagePage, MessageState, MessagesOf, PaymentNow, PersonFound, Pinned, Place, Quoted,
        Record, RecordValue, WebPage,
    },
};
use blank_whatsapp::{Charge, Content, FileRef, Money, digits, rules::address::full_phone};
use serde::Deserialize;
use serde_json::Value;

use super::{calls, failed, find, listed, selling, whole};
use crate::{
    shared::{Shared, unix_secs},
    whatsapp::{account::without_template, calls::ask_again_at, prices::PriceList},
};

/// How long Meta reviews a message that it read as an offer, when it is asked to.
const REVIEWED_WITHIN: i64 = 60 * 24 * 60 * 60;

/// The kinds of message that can ask for a payment.
const PAYABLE: [&str; 2] = ["payment", "template"];

/// A part of the list of chats.
pub(in crate::whatsapp) async fn list(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<ChatLine>, Failure> {
    let part = db.whatsapp_chats(find(asked)).await.map_err(failed)?;
    Ok(listed(part, chat_line))
}

fn chat_line(WhatsAppChatLine { chat, line, paid }: WhatsAppChatLine) -> ChatLine {
    let last = line.map(|line| match line {
        WhatsAppLine::Message(message) => LastLine::Message {
            content: Box::new(content(&message)),
            state: state(&message),
            never_left: never_left(&message),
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
    let paid = paid.map(|(amount, currency)| LastLine::Paid {
        amount: Money { amount, currency },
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
        last: paid.or(last),
    }
}

/// A part of the people with a phone number in the owner's lists.
pub(in crate::whatsapp) async fn people(
    db: &Database,
    asked: ListOf,
) -> Result<Listed<PersonFound>, Failure> {
    let ListOf { find, from, count } = asked;
    let part = db.whatsapp_people(find.search.as_deref(), from, count);
    Ok(listed(part.await.map_err(failed)?, |found| PersonFound {
        person: found.person,
        phone: found.phone,
        lists: found.lists,
    }))
}

/// What the owner's lists hold about whoever a chat is with.
pub(in crate::whatsapp) async fn records(
    db: &Database,
    asked: ChatOf,
) -> Result<Vec<Record>, Failure> {
    let by = WhatsAppBy::Person;
    let (number, phone) = match asked {
        ChatOf::Id(id) => {
            let chat = db.whatsapp_row::<WhatsAppChat>(by, &[&id]).await;
            match chat.map_err(failed)? {
                Some(chat) => (chat.number, chat.phone),
                None => return Ok(Vec::new()),
            }
        }
        ChatOf::With { number, phone } => (number, Some(phone)),
    };
    let own = db.whatsapp_row::<WhatsAppNumber>(by, &[&number]).await;
    let (Some(own), Some(phone)) = (own.map_err(failed)?, phone) else {
        return Ok(Vec::new());
    };
    let theirs = phone.clone();
    let is_theirs = move |written: &str| full_phone(written, &own.phone).as_ref() == Some(&theirs);
    let records = db.whatsapp_records(&phone, is_theirs).await;
    let value = |value: WhatsAppRecordValue| RecordValue {
        label: value.label,
        kind: value.kind,
        value: value.value,
    };
    let record = |record: WhatsAppRecord| Record {
        list: record.list,
        name: record.name,
        sheet: record.sheet,
        values: record.values.into_iter().map(value).collect(),
    };
    Ok(records.map_err(failed)?.into_iter().map(record).collect())
}

/// What stands around one chat, or nothing when the person doesn't see one.
pub(in crate::whatsapp) async fn one(
    shared: &Shared,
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
    let number = db.whatsapp_row::<WhatsAppNumber>(by, &[&chat.number]).await;
    let number = number.map_err(failed)?.filter(|_| !chat.is_group);
    let account = db.whatsapp_account(by).await.map_err(failed)?;
    let now = unix_secs() as i64;
    let allowed = |number| without_template::allowed(account.as_ref(), number, now);
    let prices = match chat.is_group {
        true => None,
        false => PriceList::now(shared, db).await.map_err(failed)?,
    };
    let who = chat.phone.as_ref().or(chat.meta_id.as_ref());
    let who = who.map(|who| (who.clone(), 1));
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
        call_price: prices.and_then(|prices| prices.sum(Charge::CallMinute, &[who?])),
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
        without_template: number.as_ref().is_some_and(allowed),
        read_as_offer_at: chat
            .read_as_offer_at
            .filter(|at| *at > now - REVIEWED_WITHIN && chat.review_asked_at.is_none()),
        free_until: chat.free_until,
    }))
}

fn may_call(chat: &WhatsAppChat) -> MayCall {
    let now = unix_secs() as i64;
    match (chat.may_call_until, chat.asked_to_call_at) {
        (Some(i64::MAX), _) => MayCall::Always,
        (Some(until), _) if until > now => MayCall::Until { until },
        (_, Some(at)) if chat.call_answer_at.is_none_or(|said| said < at) => MayCall::Asked {
            at,
            again_at: ask_again_at(chat).unwrap_or(at),
        },
        _ => MayCall::No,
    }
}

fn from_ad(chat: &WhatsAppChat) -> Option<FromAd> {
    let mut ad = Value::Object(chat.ad.as_ref()?.0.clone());
    ad["at"] = chat.from_ad_at.unwrap_or_default().into();
    FromAd::deserialize(ad).ok()
}

/// A part of what was written in one chat.
pub(in crate::whatsapp) async fn messages(
    db: &Database,
    asked: MessagesOf,
) -> Result<MessagePage, Failure> {
    let place = match asked.place {
        Place::End => WhatsAppPlace::End,
        Place::Before(id) => WhatsAppPlace::Before(id),
        Place::After(id) => WhatsAppPlace::After(id),
        Place::Around(id) => WhatsAppPlace::Around(id),
    };
    let chat = db
        .whatsapp_row::<WhatsAppChat>(WhatsAppBy::Person, &[&asked.chat])
        .await
        .map_err(failed)?;
    let part = db
        .whatsapp_lines(&asked.chat, place, asked.count)
        .await
        .map_err(failed)?;
    let asks = part.lines.iter().filter_map(|line| match line {
        WhatsAppLine::Message(message) if PAYABLE.contains(&message.kind.as_str()) => {
            Some(message.id.clone())
        }
        _ => None,
    });
    let asks: Vec<String> = asks.collect();
    let payments = match asks.is_empty() {
        true => Vec::new(),
        false => selling::payments_of(db, &asked.chat, asks).await?,
    };
    let pages = pages(db, &part.lines).await?;
    let lines = part.lines.into_iter().map(|line| match line {
        WhatsAppLine::Message(message) => {
            let page = message.page.as_ref().and_then(|address| {
                let page = pages.iter().find(|page| page.address == *address);
                page.cloned().filter(|_| message.deleted_at.is_none())
            });
            let asks = |(of, _): &&(String, PaymentNow)| *of == message.id;
            let payment = payments.iter().find(asks).map(|(_, now)| now.clone());
            Line::Message(Box::new(Message {
                payment,
                page,
                ..written(*message, &part.answered)
            }))
        }
        WhatsAppLine::Call(call) => Line::Call(Box::new(in_chat(*call, chat.as_ref()))),
    });
    Ok(MessagePage {
        lines: lines.collect(),
        more_before: part.more_before,
        more_after: part.more_after,
    })
}

/// The web pages whose cards stand under these lines.
async fn pages(db: &Database, lines: &[WhatsAppLine]) -> Result<Vec<WebPage>, Failure> {
    let of = |line: &WhatsAppLine| match line {
        WhatsAppLine::Message(message) => message.page.clone(),
        WhatsAppLine::Call(_) => None,
    };
    let addresses: Vec<String> = lines.iter().filter_map(of).collect();
    if addresses.is_empty() {
        return Ok(Vec::new());
    }
    let pages = db.whatsapp_pages(addresses).await.map_err(failed)?;
    let page = |page: WhatsAppPage| WebPage {
        address: page.address,
        title: page.title,
        text: page.text,
        picture: page.picture.map(|path| FileRef {
            path: Some(path),
            ..FileRef::default()
        }),
    };
    Ok(pages.into_iter().map(page).collect())
}

fn in_chat(call: WhatsAppCall, chat: Option<&WhatsAppChat>) -> Call {
    let person = chat.map(|chat| chat.person.clone()).unwrap_or_default();
    calls::call(call, person, chat.and_then(|chat| chat.phone.clone()))
}

fn written(message: WhatsAppMessage, answered: &HashMap<String, WhatsAppMessage>) -> Message {
    let mut read_by = Vec::new();
    let mut delivered_to = Vec::new();
    for member in message.members.iter() {
        let Some(person) = member["person"].as_str() else {
            continue;
        };
        if member["read_at"].is_i64() {
            read_by.push(person.to_string());
        } else if member["delivered_at"].is_i64() {
            delivered_to.push(person.to_string());
        }
    }
    let answers = message.answers.as_ref().map(|id| match answered.get(id) {
        Some(quoted) => Quoted {
            id: Some(quoted.id.clone()),
            from_customer: quoted.from_customer,
            by: quoted.sent_by.clone(),
            content: Some(Box::new(content(quoted))),
        },
        None => Quoted {
            id: None,
            from_customer: !message.from_customer,
            by: None,
            content: None,
        },
    });
    let reactions = message.reactions.iter();
    Message {
        content: content(&message),
        state: state(&message),
        reactions: reactions
            .filter_map(|kept| Deserialize::deserialize(kept).ok())
            .collect(),
        answers,
        read_by,
        delivered_to,
        payment: None,
        page: None,
        id: message.id,
        from_customer: message.from_customer,
        by: message.sent_by,
        at: message.at,
        delivered_at: message.delivered_at,
        read_at: message.read_at,
        played_at: message.played_at,
        why: message.why,
        error: message.error,
        try_again_at: message.try_again_at,
        campaign: message.campaign,
        edited_at: message.edited_at,
        pinned_until: message.pinned_at.and(message.pinned_until),
        transcript: message.transcript,
    }
}

/// What a message holds. What was taken back is no longer shown, and what Blank can't read
/// is shown as something Meta doesn't pass on.
pub(super) fn content(message: &WhatsAppMessage) -> Content {
    if message.deleted_at.is_some() {
        return Content::Deleted;
    }
    Content::deserialize(Value::Object(message.content.0.clone())).unwrap_or(Content::Unsupported)
}

/// What never left Blank has neither words nor a number of Meta's for what went wrong.
fn never_left(message: &WhatsAppMessage) -> bool {
    message.state.as_deref() == Some("failed") && message.why.is_none() && message.error.is_none()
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
