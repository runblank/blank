//! Who a window writes to, and what their phone shows of the business.

use blank_protocol::{
    call,
    whatsapp::{ByName, Chat, ChatOf, Profile},
};
use gpui::{App, Entity, Task};

use crate::store::Store;

/// A chat with what the business says about itself on the number the chat is on.
#[derive(Clone)]
pub struct ToWhom {
    pub chat: Chat,
    pub business: Profile,
}

impl ToWhom {
    /// The name their phone shows above the chat.
    pub fn business_name(&self) -> String {
        match self.business.name.is_empty() {
            true => self.chat.number.clone(),
            false => self.business.name.clone(),
        }
    }

    /// Reads a chat by its id, or by a phone number when there is none of that name yet.
    pub fn read(store: &Entity<Store>, chat: &str, cx: &mut App) -> Task<Option<Self>> {
        let store = store.clone();
        let asked = if chat.starts_with('+') {
            let standing = store.read(cx).whatsapp();
            let numbers = standing.into_iter().flat_map(|standing| &standing.numbers);
            let with = |number: &str| ChatOf::With {
                number: number.to_string(),
                phone: chat.to_string(),
            };
            numbers.map(|number| with(&number.name)).collect()
        } else {
            vec![ChatOf::Id(chat.to_string())]
        };
        cx.spawn(async move |cx| {
            let mut found = None;
            for of in asked {
                let chat =
                    cx.update(|cx| store.read(cx).whatsapp_ask::<call::WhatsAppChat>(of, cx));
                found = chat?.await.ok().flatten();
                if found.is_some() {
                    break;
                }
            }
            let chat = found?;
            let named = ByName {
                name: chat.number.clone(),
            };
            let number = cx.update(|cx| {
                store
                    .read(cx)
                    .whatsapp_ask::<call::WhatsAppNumber>(named, cx)
            });
            let number = match number {
                Some(number) => number.await.ok().flatten(),
                None => None,
            };
            let business = number.map(|number| number.profile).unwrap_or_default();
            Some(Self { chat, business })
        })
    }
}
