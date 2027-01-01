//! Who a window writes to, and what their phone shows of the business.

use std::collections::VecDeque;

use blank_protocol::{
    call,
    whatsapp::{ByName, Chat, ChatOf, Profile},
};
use gpui::{App, AppContext, Context, Entity, Subscription, Task};

use crate::{store::Store, whatsapp::chats::chats_with};

/// A chat with what the business says about itself on the number the chat is on.
#[derive(Clone)]
pub struct ToWhom {
    pub chat: Chat,
    pub business: Profile,
}

impl ToWhom {
    /// The name their phone shows above the chat.
    pub fn business_name(&self) -> String {
        name_on_phone(&self.business, &self.chat.number)
    }

    /// Reads a chat by its id, or the newest with a phone number.
    pub fn read(store: &Entity<Store>, chat: &str, cx: &mut App) -> Task<Option<Self>> {
        let store = store.clone();
        let newest = chat.starts_with('+').then(|| {
            let newest = chats_with(vec![chat.to_string()], 1);
            store
                .read(cx)
                .whatsapp_ask::<call::WhatsAppChats>(newest, cx)
        });
        // The list leaves some chats out, so each number is asked too.
        let mut asked: VecDeque<ChatOf> = if newest.is_some() {
            let standing = store.read(cx).whatsapp();
            let numbers = standing.into_iter().flat_map(|standing| &standing.numbers);
            let with = |number: &str| ChatOf::With {
                number: number.to_string(),
                phone: chat.to_string(),
            };
            numbers.map(|number| with(&number.name)).collect()
        } else {
            [ChatOf::Id(chat.to_string())].into()
        };
        cx.spawn(async move |cx| {
            if let Some(newest) = newest.flatten() {
                let newest = newest.await.ok()?.rows.into_iter().next();
                if let Some(chat) = newest {
                    asked.push_front(ChatOf::Id(chat.id));
                }
            }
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
            let business = cx.update(|cx| business_on(&store, &chat.number, cx)).await;
            Some(Self { chat, business })
        })
    }
}

/// Runs `then` once it is known which numbers the business has: at once, or a moment after
/// Blank was opened. Keep what it gives until then.
pub fn once_known<T: 'static>(
    store: Option<Entity<Store>>,
    this: &mut T,
    cx: &mut Context<T>,
    then: fn(&mut T, &mut Context<T>),
) -> Option<Subscription> {
    let store = store?;
    if store.read(cx).whatsapp().is_some() {
        then(this, cx);
        return None;
    }
    let mut waits = true;
    Some(cx.observe(&store, move |this, store, cx| {
        if waits && store.read(cx).whatsapp().is_some() {
            waits = false;
            then(this, cx);
        }
    }))
}

/// What the business says about itself on the number with this name.
pub fn business_on(store: &Entity<Store>, number: &str, cx: &App) -> Task<Profile> {
    let named = ByName {
        name: number.to_string(),
    };
    let store = store.read(cx);
    let asked = store.whatsapp_ask::<call::WhatsAppNumber>(named, cx);
    cx.background_spawn(async move {
        let found = match asked {
            Some(asked) => asked.await.ok().flatten(),
            None => None,
        };
        found.map(|number| number.profile).unwrap_or_default()
    })
}

/// The name a phone shows above a chat with the business: its own, or the one of the number.
pub fn name_on_phone(business: &Profile, number: &str) -> String {
    match business.name.is_empty() {
        true => number.to_string(),
        false => business.name.clone(),
    }
}
