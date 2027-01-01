//! All chats at the left and the open one at the right.

use std::collections::HashMap;

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{ListOf, Part, WhatsAppNews},
};
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*,
};

use super::{
    ChatList, ListEvent, PART, new_chat_button,
    open_chat::{OpenChat, OpenChatEvent, Who},
    shown,
};
use crate::whatsapp::{Frame, Place, PlaceView, Somebody};

/// All chats and the open one.
pub struct ChatsView {
    frame: Frame,
    /// Where to go once there is something to open a chat in.
    wanted: Option<Place>,
    parts: Option<Parts>,
    /// The parts of the list that are being read, by their first row.
    reading: HashMap<usize, Task<()>>,
}

/// The two halves of the view. They need a window, so they are made when it is first drawn.
struct Parts {
    list: Entity<ChatList>,
    open: Entity<OpenChat>,
    _heard: Vec<Subscription>,
}

impl ChatsView {
    pub fn new(place: Place, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            wanted: Some(place),
            parts: None,
            reading: HashMap::new(),
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Parts {
        let list = cx.new(|cx| ChatList::new(window, cx));
        let open = cx.new(|cx| OpenChat::new(self.frame.clone(), false, window, cx));
        let heard = vec![
            cx.subscribe(&list, Self::listed),
            cx.subscribe(&open, |this, _, event, cx| match event {
                OpenChatEvent::Found(chat) => this.mark(Some(chat.clone()), cx),
                OpenChatEvent::WriteTo(somebody) => {
                    this.show(Who::With(somebody.clone()), cx);
                }
            }),
        ];
        Parts {
            list,
            open,
            _heard: heard,
        }
    }

    /// Opens a chat at the right and marks it at the left.
    fn show(&mut self, who: Who, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let marked = match &who {
            Who::Chat(id) => Some(id.clone().into()),
            Who::With(_) => None,
        };
        parts.open.update(cx, |open, cx| open.open(who, cx));
        self.mark(marked, cx);
    }

    fn mark(&mut self, chat: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(parts) = &self.parts {
            parts.list.update(cx, |list, cx| list.set_open(chat, cx));
        }
    }

    fn listed(&mut self, _: Entity<ChatList>, event: &ListEvent, cx: &mut Context<Self>) {
        match event {
            ListEvent::Open(chat) => self.show(Who::Chat(chat.to_string()), cx),
            ListEvent::Changed => self.reading.clear(),
            ListEvent::Read(from) => self.read(*from, cx),
            ListEvent::Back | ListEvent::SendAgain => {}
        }
    }

    /// Reads the part of the list from the row `from` on.
    fn read(&mut self, from: usize, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let list = parts.list.clone();
        let asked = ListOf {
            find: ListQuery::default(),
            from: from as u64,
            count: PART as u64,
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppChats>(asked, cx))
        else {
            list.update(cx, |list, _| list.read_failed(from));
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let found = asked.await;
            this.update(cx, |this, cx| {
                this.reading.remove(&from);
                let Ok(found) = found else {
                    list.update(cx, |list, _| list.read_failed(from));
                    return;
                };
                let rows = found.rows.into_iter().map(shown::chat_line).collect();
                list.update(cx, |list, cx| list.set_rows(from, rows, found.total, cx));
                this.open_first(cx);
            })
            .ok();
        });
        self.reading.insert(from, task);
    }

    /// Opens the newest chat while none is open.
    fn open_first(&mut self, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        if parts.open.read(cx).who().is_none()
            && let Some(first) = parts.list.read(cx).rows().first()
        {
            self.show(Who::Chat(first.id.to_string()), cx);
        }
    }
}

/// Which chat a place names: by its id, or by a phone number with its country code. The
/// first number of the business writes to somebody new.
fn who(chat: String, frame: &Frame, cx: &App) -> Who {
    if !chat.starts_with('+') {
        return Who::Chat(chat);
    }
    let standing = frame.store().and_then(|store| store.read(cx).whatsapp());
    let number = standing.and_then(|standing| standing.numbers.first());
    Who::With(Somebody {
        name: String::new(),
        phone: chat,
        number: number.map(|number| number.name.clone()).unwrap_or_default(),
    })
}

impl PlaceView for ChatsView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![new_chat_button(&self.frame)]
    }

    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        if self.parts.is_none() {
            self.wanted = Some(place.clone());
            return;
        }
        match place {
            Place::ChatWith(somebody) => self.show(Who::With(somebody.clone()), cx),
            Place::Chats { chat: Some(chat) } => {
                let who = who(chat.clone(), &self.frame, cx);
                self.show(who, cx);
            }
            _ => {}
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        if news.parts.contains(&Part::Chats) {
            parts.list.update(cx, |list, cx| list.read_again(cx));
        }
        parts.open.update(cx, |open, cx| open.heard(news, cx));
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.parts.as_ref().is_some_and(|parts| {
            parts.list.update(cx, |list, cx| list.dismiss(cx))
                || parts.open.update(cx, |open, cx| open.dismiss(cx))
        })
    }
}

impl Render for ChatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.parts.is_none() {
            let parts = self.make(window, cx);
            let list = parts.list.clone();
            self.parts = Some(parts);
            if let Some(place) = self.wanted.take() {
                self.go(&place, cx);
            }
            list.update(cx, |list, cx| list.read_again(cx));
        }
        let parts = self.parts.as_ref();
        div()
            .flex()
            .size_full()
            .min_h_0()
            .children(parts.map(|parts| parts.list.clone()))
            .children(parts.map(|parts| parts.open.clone()))
    }
}
