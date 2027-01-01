//! The chats a number had on its phone before it was connected. Meta sends them in pieces, in
//! any order, and the files in them later and one by one.

use serde_json::Value;

use super::{MessageCame, Who, text};
use crate::digits;

/// Meta's number for an owner who didn't want to share the old chats.
const NOT_SHARED: i64 = 2_593_109;

/// One piece of the old chats.
pub struct OldChats<'a> {
    /// How much of everything has come with this piece, in percent.
    pub percent: u8,
    /// The owner didn't want to share them, so nothing comes.
    pub declined: bool,
    chats: Vec<(Who, &'a Value)>,
    /// The digits of the business's own number.
    own: String,
}

/// One old message as Meta sends it, and the chat it stands in.
pub struct OldMessage<'a> {
    pub whole: &'a Value,
    pub chat: &'a Value,
    /// Missing when it can't be read.
    pub read: Option<Vec<Before>>,
}

/// An old message.
pub struct Before {
    pub came: MessageCame,
    /// How far it got when it is from the business. Missing when Meta doesn't say.
    pub state: Option<&'static str>,
}

impl<'a> OldChats<'a> {
    /// The pieces in a change.
    pub fn all(value: &'a Value) -> Vec<OldChats<'a>> {
        let own = text(&value["metadata"]["display_phone_number"]);
        let pieces = value["history"].as_array().into_iter().flatten();
        let pieces = pieces.map(|piece| {
            let errors = piece["errors"].as_array().into_iter().flatten();
            let chats = piece["threads"].as_array().into_iter().flatten();
            OldChats {
                percent: piece["metadata"]["progress"].as_u64().unwrap_or(0).min(100) as u8,
                declined: errors.into_iter().any(|error| error["code"] == NOT_SHARED),
                chats: chats.filter_map(whose).collect(),
                own: own.map(digits).unwrap_or_default(),
            }
        });
        pieces.collect()
    }

    /// The messages in this piece.
    pub fn messages(&self) -> impl Iterator<Item = OldMessage<'a>> {
        self.chats.iter().flat_map(|(who, chat)| {
            let messages = chat["messages"].as_array().into_iter().flatten();
            messages.map(|whole| OldMessage {
                whole,
                chat,
                read: self.read(who, whole),
            })
        })
    }

    fn read(&self, who: &Who, message: &Value) -> Option<Vec<Before>> {
        // Somebody who hides their number has no `from`, but Meta's id.
        let ours = message["from_user_id"].is_null()
            && text(&message["from"]).is_some_and(|from| digits(from) == self.own);
        let state = match message["history_context"]["status"].as_str() {
            Some("SENT") => Some("accepted"),
            Some("DELIVERED") => Some("delivered"),
            Some("READ" | "PLAYED") => Some("read"),
            Some("ERROR") => Some("failed"),
            _ => None,
        };
        let came = MessageCame::of(who.clone(), message, !ours)?;
        let old = came.into_iter().map(|came| Before {
            came,
            state: state.filter(|_| ours),
        });
        Some(old.collect())
    }
}

/// Whose chat this is.
fn whose(chat: &Value) -> Option<(Who, &Value)> {
    let context = &chat["context"];
    let phone = match text(&context["wa_id"]) {
        Some(_) => &context["wa_id"],
        None => &chat["id"],
    };
    let mut who = Who::named(phone, &context["user_id"])?;
    who.username = text(&context["username"]).map(str::to_string);
    Some((who, chat))
}
