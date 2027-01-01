//! Messages as Meta tells of them: the ones customers wrote, and the ones somebody wrote on the
//! phone of the business.

use serde_json::Value;

use super::{Who, content, text, written};
use crate::account::moment;
use crate::{CallAnswer, Content, digits};

/// One thing that happened in a chat.
#[derive(Clone, PartialEq)]
pub struct MessageCame {
    /// Meta's id of it.
    pub id: String,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    /// The customer, also when it is from the phone of the business. In a group, who wrote it.
    pub who: Who,
    /// Meta's id of the group it was written in.
    pub group: Option<String>,
    pub from_customer: bool,
    /// Meta's id of the message it answers.
    pub answers: Option<String>,
    /// The ad that brought them here.
    pub ad: Option<Ad>,
    pub said: Said,
}

/// What happened.
#[derive(Clone, PartialEq)]
pub enum Said {
    /// A message of its own.
    Message {
        content: Content,
        /// Meta's id of the file in it, which still has to be fetched.
        file: Option<String>,
        /// Blank knows this kind of message. Otherwise it is shown as not supported.
        known: bool,
    },
    /// A reaction to a message, or none any more.
    Reaction { to: String, emoji: Option<String> },
    /// A message, or what stands under its file, has other words now.
    Edited { message: String, text: String },
    /// A message was taken back.
    Deleted { message: String },
    /// The customer has another phone number, or another id at Meta. Who they were is the
    /// writer.
    Moved { now: Who },
    /// Whether the business may call them. Meta says it by itself when they call, and when they
    /// missed too many calls.
    MayCall { answer: CallAnswer, by_itself: bool },
    /// The customer's security code changed.
    CodeChanged,
}

/// An ad that opens a chat, as the customer saw it.
#[derive(Clone, PartialEq, Eq)]
pub struct Ad {
    pub title: String,
    pub text: String,
    /// Where the ad stands.
    pub address: Option<String>,
    /// Where its picture can be fetched.
    pub picture: Option<String>,
}

impl MessageCame {
    /// Reads one message out of a change. `value` is the value of the change and has the names
    /// of the people in it. Several contacts sent at once become one message each. Gives
    /// nothing when it can't be read. Of a file that the business once sent from its phone,
    /// Meta doesn't say who got it.
    pub fn read(value: &Value, message: &Value, from_customer: bool) -> Option<Vec<MessageCame>> {
        if from_customer && by_the_business(value, message) {
            return MessageCame::of(Who::default(), message, false);
        }
        let who = match from_customer {
            true => named_by_writer(message),
            false => Who::named(&message["to"], &message["to_user_id"]),
        }?;
        let list = match from_customer {
            true => &value["messages"],
            false => &value["message_echoes"],
        };
        let alone = list.as_array().is_some_and(|all| all.len() == 1);
        MessageCame::of(who.with_contact(value, alone), message, from_customer)
    }

    /// Reads a message when it is known whose chat it is in.
    pub(super) fn of(who: Who, message: &Value, from_customer: bool) -> Option<Vec<MessageCame>> {
        let id = text(&message["id"])?;
        let at = moment(&message["timestamp"])?;
        let said = Said::read(message)?;
        let all = said
            .into_iter()
            .enumerate()
            .map(|(place, said)| MessageCame {
                id: match place {
                    0 => id.to_string(),
                    more => format!("{id}#{}", more + 1),
                },
                at,
                who: who.clone(),
                group: text(&message["group_id"]).map(str::to_string),
                from_customer,
                answers: text(&message["context"]["id"]).map(str::to_string),
                ad: Ad::read(&message["referral"]),
                said,
            });
        Some(all.collect())
    }
}

/// Whether the business itself wrote a message that stands among those of customers.
fn by_the_business(value: &Value, message: &Value) -> bool {
    let own = text(&value["metadata"]["display_phone_number"]).map(digits);
    let from = text(&message["from"]).map(digits);
    message["from_user_id"].is_null() && from.is_some() && from == own
}

/// Who wrote a message. When somebody's number or id changed, it is who they were before.
fn named_by_writer(message: &Value) -> Option<Who> {
    let id = match text(&message["system"]["previous_user_id"]) {
        Some(_) => &message["system"]["previous_user_id"],
        None => &message["from_user_id"],
    };
    Who::named(&message["from"], id)
}

impl Said {
    /// What one message says. Only several contacts are more than one thing.
    fn read(message: &Value) -> Option<Vec<Said>> {
        let kind = text(&message["type"])?;
        let inside = &message[kind];
        let other = || text(&inside["original_message_id"]).map(str::to_string);
        Some(vec![match kind {
            "reaction" => Said::Reaction {
                to: text(&inside["message_id"])?.to_string(),
                emoji: text(&inside["emoji"]).map(str::to_string),
            },
            "edit" => Said::Edited {
                message: other()?,
                text: new_words(&inside["message"])?,
            },
            "revoke" => Said::Deleted { message: other()? },
            "system" => match inside["type"].as_str()? {
                "user_changed_number" | "user_changed_user_id" => Said::Moved {
                    now: Who::named(&inside["wa_id"], &inside["user_id"])?,
                },
                "customer_identity_changed" => Said::CodeChanged,
                _ => return None,
            },
            "text" => match content::about_product(&message["context"], &inside["body"]) {
                Some(said) => said,
                None => return Some(content::read(kind, inside)),
            },
            _ => return Some(content::read(kind, inside)),
        }])
    }
}

/// The words a message has after it was changed.
fn new_words(message: &Value) -> Option<String> {
    let kind = text(&message["type"])?;
    Some(match kind {
        "text" => text(&message["text"]["body"])?.to_string(),
        _ if message[kind].is_object() => written(&message[kind]["caption"]),
        _ => return None,
    })
}

impl Ad {
    fn read(referral: &Value) -> Option<Ad> {
        let found = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| text(&referral[*key]))
                .map(str::to_string)
        };
        referral.is_object().then(|| Ad {
            title: written(&referral["headline"]),
            text: written(&referral["body"]),
            address: found(&["source_url"]),
            picture: found(&["image_url", "thumbnail_url"]),
        })
    }
}
