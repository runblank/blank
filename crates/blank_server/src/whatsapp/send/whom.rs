//! Who gets a message, and from which number.

use blank_core::Filter;
use blank_db::{
    Database, WhatsAppBy, WhatsAppChat, WhatsAppChats, WhatsAppFind, WhatsAppGroup, WhatsAppNumber,
};
use blank_whatsapp::{Refusal, digits, rules::address::is_phone};

use crate::whatsapp::functions::{Work, broke};

/// What an agent can name somebody by.
const NAMES: &str = "the chat's id, a group's id, or a phone number with its country code";

/// A person or a group, on the number they are written to from.
pub(super) struct Whom {
    /// Without an id while there is no chat with them yet.
    pub(super) chat: WhatsAppChat,
    pub(super) group: Option<WhatsAppGroup>,
    pub(super) number: WhatsAppNumber,
}

impl Whom {
    /// Finds who is meant: by the id of a chat, by a phone number, or by a name that only one
    /// chat has.
    pub(super) async fn find(
        work: &Work,
        to: &str,
        from: Option<&str>,
    ) -> Result<Whom, Vec<Refusal>> {
        let to = to.trim();
        let numbers = work.db.whatsapp_numbers(WhatsAppBy::Person).await;
        let numbers = numbers.map_err(broke)?;
        let from = match from {
            Some(from) if !numbers.iter().any(|number| number.name == from) => {
                return Err(vec![which_number(&numbers)]);
            }
            from => from,
        };
        let by_id = work.db.whatsapp_row(WhatsAppBy::Person, &[to]).await;
        let chat: Option<WhatsAppChat> = match by_id.map_err(broke)? {
            Some(chat) => Some(on(work, chat, from).await?),
            None if is_phone(to) => {
                let phone = format!("+{}", digits(to));
                let found = chats(work, "phone", &phone, from).await?;
                match (found.into_iter().next(), from, &numbers[..]) {
                    (Some(chat), ..) => Some(chat),
                    (None, Some(number), _) => Some(new(work, phone, number).await?),
                    (None, None, [only]) => Some(new(work, phone, &only.name).await?),
                    _ => return Err(vec![which_number(&numbers)]),
                }
            }
            None => the_one(to, chats(work, "person", to, from).await?)?,
        };
        let number = |chat: &WhatsAppChat| {
            let mut numbers = numbers.iter();
            numbers.find(|number| number.name == chat.number).cloned()
        };
        let Some((chat, number)) = chat
            .and_then(|chat| Some((number(&chat)?, chat)))
            .map(|(number, chat)| (chat, number))
        else {
            return Err(vec![no_chat("to").next(NAMES)]);
        };
        let group = match chat.is_group {
            true => {
                let row = work.db.whatsapp_row(WhatsAppBy::Person, &[&chat.id]);
                row.await.map_err(broke)?
            }
            false => None,
        };
        Ok(Whom {
            chat,
            group,
            number,
        })
    }

    /// The phone number, or Meta's id of somebody without one.
    pub(super) fn who(&self) -> String {
        let chat = &self.chat;
        let who = chat.phone.clone().or_else(|| chat.meta_id.clone());
        who.unwrap_or_else(|| chat.id.clone())
    }

    /// What they are called here.
    pub(super) fn name(&self) -> String {
        match self.chat.person.is_empty() {
            true => self.who(),
            false => self.chat.person.clone(),
        }
    }
}

/// The same person on another number, when one is named.
async fn on(
    work: &Work,
    chat: WhatsAppChat,
    from: Option<&str>,
) -> Result<WhatsAppChat, Vec<Refusal>> {
    let (Some(from), Some(phone), false) = (from, &chat.phone, chat.is_group) else {
        return Ok(chat);
    };
    if from == chat.number {
        return Ok(chat);
    }
    let there = work.db.whatsapp_chat_with(WhatsAppBy::Person, from, phone);
    Ok(match there.await.map_err(broke)? {
        Some(there) => there,
        None => WhatsAppChat {
            person: chat.person,
            phone: chat.phone,
            number: from.to_string(),
            ..WhatsAppChat::default()
        },
    })
}

/// What one of the owner's lists calls whoever has this phone number.
pub(in crate::whatsapp) async fn name_in_lists(
    db: &Database,
    phone: &str,
) -> anyhow::Result<Option<String>> {
    let known = db.whatsapp_people(Some(phone), 0, 1).await?;
    let known = known.rows.into_iter().next();
    let known = known.filter(|known| digits(&known.phone) == digits(phone));
    Ok(known.map(|known| known.person))
}

/// Somebody who has no chat yet, with their name when one of the owner's lists has it.
async fn new(work: &Work, phone: String, number: &str) -> Result<WhatsAppChat, Vec<Refusal>> {
    let person = name_in_lists(&work.db, &phone).await.map_err(broke)?;
    Ok(WhatsAppChat {
        person: person.unwrap_or_default(),
        phone: Some(phone),
        number: number.to_string(),
        ..WhatsAppChat::default()
    })
}

/// The chats with this in one column, the newest first.
async fn chats(
    work: &Work,
    column: &str,
    value: &str,
    from: Option<&str>,
) -> Result<Vec<WhatsAppChat>, Vec<Refusal>> {
    let keep = |column: &str, value: &str| Filter {
        column: column.to_string(),
        keep: vec![value.to_string()],
        from: None,
        to: None,
    };
    let mut find = WhatsAppFind {
        count: 10,
        ..WhatsAppFind::default()
    };
    find.find.filters.push(keep(column, value));
    if let Some(from) = from {
        find.find.filters.push(keep("number", from));
    }
    let found = work.db.whatsapp_list(WhatsAppChats::All, find).await;
    Ok(found.map_err(broke)?.rows)
}

/// The newest of these chats, when all of them are with the same person.
fn the_one(to: &str, found: Vec<WhatsAppChat>) -> Result<Option<WhatsAppChat>, Vec<Refusal>> {
    let same = |one: &WhatsAppChat| one.phone.is_some() && one.phone == found[0].phone;
    if found.len() > 1 && !found.iter().all(same) {
        let ids: Vec<&str> = found.iter().map(|chat| chat.id.as_str()).collect();
        let why = format!("There are several chats with {to}: {}.", ids.join(", "));
        return Err(vec![Refusal::at("to", why).next(NAMES)]);
    }
    Ok(found.into_iter().next())
}

pub(super) fn no_chat(at: &str) -> Refusal {
    Refusal::at(at, "There is no chat with this id.")
}

pub(in crate::whatsapp) fn which_number(numbers: &[WhatsAppNumber]) -> Refusal {
    let names: Vec<&str> = numbers.iter().map(|number| number.name.as_str()).collect();
    Refusal::at("from", format!("from is one of {}.", names.join(", ")))
}
