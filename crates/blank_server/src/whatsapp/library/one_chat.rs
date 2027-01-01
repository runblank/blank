//! What an AI may do while it reads what a customer wrote. Nobody asked it for anything and
//! nobody looks on, so it has only the functions that reach this one customer, and the one that
//! hands the customer to a person.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI64, Ordering},
};

use blank_db::{Database, WhatsAppBy, WhatsAppChat, WhatsAppMessage, WhatsAppPayment};
use blank_whatsapp::{AskPerson, Function, Listed, PersonStep, Reach};
use serde::Deserialize;
use serde_json::Value;

use super::call::no;

/// What to do with everything a reading can't.
const INSTEAD: &str = "only what reaches this customer. Leave the rest to the team, who see the \
                       chat as not answered";

/// The next number for a session. They are below nothing, so no turn of a person has one.
static NEXT: AtomicI64 = AtomicI64::new(-1);

/// The chat that a session reads.
#[derive(Clone)]
pub(crate) struct OneChat {
    /// Its id.
    pub(super) chat: String,
    /// What the session is known by in place of a person's turn, for its files and for what
    /// it has sent already.
    pub(super) turn: i64,
    /// Whether something was done in it.
    did: Arc<AtomicBool>,
}

impl OneChat {
    pub(super) fn new(chat: &str) -> OneChat {
        OneChat {
            chat: chat.to_string(),
            turn: NEXT.fetch_sub(1, Ordering::Relaxed),
            did: Arc::default(),
        }
    }

    pub(super) fn done(&self) {
        self.did.store(true, Ordering::Relaxed);
    }

    pub(super) fn did(&self) -> bool {
        self.did.load(Ordering::Relaxed)
    }

    /// Refuses a call that reaches further than this customer.
    pub(super) async fn may(
        &self,
        db: &Database,
        function: &Listed,
        with: &Value,
    ) -> Result<(), Value> {
        let name = function.name;
        if !is_open(function) {
            let why = format!("{name} isn't open while you read a chat.");
            return Err(no(&why, INSTEAD));
        }
        if name == AskPerson::NAME {
            return self.may_ask(db, with).await;
        }
        // Another number, or a link that ends the one others have, is more than an answer.
        let more = ["from", "new_link"];
        let more = more.iter().find(|field| given(&with[**field]));
        if let Some(field) = more {
            let why = format!("{field} isn't open while you read a chat.");
            return Err(no(&why, "the same call without it"));
        }
        let here = match (&with["to"], &with["message"], &with["order"]) {
            (Value::String(to), ..) => *to == self.chat,
            (Value::Array(all), ..) => !all.is_empty() && all.iter().all(|to| *to == self.chat),
            (_, Value::String(message), _) => {
                let found = db.whatsapp_row::<WhatsAppMessage>(WhatsAppBy::Person, &[message]);
                let found = found.await.ok().flatten();
                found.is_some_and(|message| message.chat == self.chat)
            }
            (_, _, Value::String(order)) => {
                let found = db.whatsapp_row::<WhatsAppPayment>(WhatsAppBy::Person, &[order]);
                let found = found.await.ok().flatten();
                found.is_some_and(|order| order.chat == self.chat)
            }
            _ => false,
        };
        match here {
            true => Ok(()),
            false => {
                let why = format!(
                    "You read the chat {}, and this is about another.",
                    self.chat
                );
                Err(no(&why, INSTEAD))
            }
        }
    }

    /// Lets a person be asked for what this customer needs, and for nothing else.
    async fn may_ask(&self, db: &Database, with: &Value) -> Result<(), Value> {
        let found = db.whatsapp_row::<WhatsAppChat>(WhatsAppBy::Person, &[&self.chat]);
        let Some(chat) = found.await.ok().flatten() else {
            return Err(no("The chat isn't there any more.", "nothing"));
        };
        let called = [Some(chat.person), chat.phone, chat.username];
        let called = called.into_iter().flatten().filter(|name| !name.is_empty());
        let called: Vec<String> = called.collect();
        let for_them = matches!(
            PersonStep::deserialize(&with["step"]),
            Ok(PersonStep::AnswerCustomer | PersonStep::CallSomebody)
        );
        if for_them && called.iter().any(|name| with["about"] == *name) {
            return Ok(());
        }
        let who = called.first().map(String::as_str).unwrap_or_default();
        let why = "While you read a chat, a person can only be asked about this customer.";
        let instead = format!("the step answer a customer or call somebody, about {who}");
        Err(no(why, &instead))
    }
}

/// Whether the AI has this function while it reads a chat.
pub(super) fn is_open(function: &Listed) -> bool {
    function.reach == Reach::Person || function.name == AskPerson::NAME
}

fn given(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
}
