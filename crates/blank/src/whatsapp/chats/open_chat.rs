//! The open chat with its messages as the server has them: read in parts, read again when
//! something changed, and everything somebody does in it.

use std::{rc::Rc, time::Duration};

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{
        Chat, ChatOf, Group, GroupOf, InChat, Line, ListOf, MessagePage, MessagesOf, Part, Place,
        WhatsAppNews,
    },
};
use blank_ui::{Toast, ToastHolder, ToastTone};
use blank_whatsapp::{
    ChangePerson, FileRef, Function, MarkAction, MarkMessage, PersonAction, Refund, SendAgain,
};
use gpui::{
    App, Context, Entity, EventEmitter, IntoElement, Pixels, Render, SharedString, Subscription,
    Task, Window, div, prelude::*, px,
};

use super::{
    Bottom, ChatEvent, ChatItem, ChatView, Head, Quoted,
    files::{FileEvent, Files},
    in_group::{group_head, group_lock, group_pins},
    in_short::in_short,
    permission::answer_template,
    shop::ShopHere,
    shown,
};
use crate::{
    cloud_file::now_secs,
    store::StoreEvent,
    whatsapp::{
        self, Frame, Somebody,
        call::{
            button::{CallButton, Whom},
            name,
        },
        frame::first_why,
        leaving::about,
        parts::{Trouble, written_phone},
        payments::{
            order::{OrderNow, order_in},
            order_menu::OrderEvent,
            update_order::UpdateOrder,
        },
        playing::{PlayEvent, Playing},
        write::{send, write_box::WriteBox},
    },
};

/// How many messages are read at once, and the most that are read again after a change.
const PART: u64 = 50;
const MOST: u64 = 200;

/// Which chat is open.
#[derive(Clone, PartialEq, Eq)]
pub enum Who {
    /// The chat with this id.
    Chat(String),
    /// The chat with somebody, when there is one.
    With(Somebody),
    /// The chat with whoever has this phone number, on whichever number of the business.
    Phone(String),
}

/// Asks for the chats with any of these phone numbers, the newest first.
pub(crate) fn chats_with(phones: Vec<String>, count: u64) -> ListOf {
    let with = Filter {
        column: "phone".to_string(),
        keep: phones,
        from: None,
        to: None,
    };
    ListOf {
        find: ListQuery {
            filters: vec![with],
            ..ListQuery::default()
        },
        from: 0,
        count,
    }
}

/// What the open chat tells its owner.
#[derive(Clone, PartialEq, Eq)]
pub enum OpenChatEvent {
    /// The chat with somebody is the one with this id.
    Found(SharedString),
    /// Write to somebody whose contact stands in a message.
    WriteTo(Somebody),
}

/// The open chat.
pub struct OpenChat {
    pub(super) frame: Frame,
    who: Option<Who>,
    /// The message it was opened at, when that isn't its end.
    at: Option<String>,
    /// That message was drawn once, so that it is known what stands below it.
    at_drawn: bool,
    pub(super) chat: Option<Chat>,
    /// The group, when it is the chat of one.
    pub(super) group: Option<Group>,
    /// Something stands at the right of the chat.
    pub(super) has_side: bool,
    view: Entity<ChatView>,
    call: Entity<CallButton>,
    files: Entity<Files>,
    playing: Entity<Playing>,
    shop: Entity<ShopHere>,
    write: Entity<WriteBox>,
    toasts: Entity<ToastHolder>,
    next_toast: u64,
    /// The people a campaign did not reach are only looked at, not written to.
    only_looks: bool,
    /// Its newest messages are where somebody can see them.
    in_sight: bool,
    /// The id of the oldest line that was read.
    oldest: Option<String>,
    reading: Option<Task<()>>,
    /// Something changed while it was read, so it has to be read once more.
    stale: bool,
    reading_older: Option<Task<()>>,
    reading_newer: Option<Task<()>>,
    /// Looks whether another chat took in the open one.
    joining: Option<Task<()>>,
    /// The row is looked for that somebody's answers became.
    pub(super) finding_row: Option<Task<()>>,
    /// The newest message the server was told that somebody here saw.
    seen: Option<SharedString>,
    /// Waits until they can no longer be written to.
    closes: Option<Task<()>>,
    /// What is wrong at Meta or with the number, and keeps the chat from being written in.
    trouble: Option<Trouble>,
    _heard: Vec<Subscription>,
}

impl EventEmitter<OpenChatEvent> for OpenChat {}

impl OpenChat {
    pub fn new(
        frame: Frame,
        only_looks: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let playing = cx.new(|cx| Playing::new(frame.store().cloned(), cx));
        let pictures = files.clone();
        let call = cx.new(|cx| CallButton::new(frame.clone(), cx));
        let button = call.clone();
        let view = cx.new(|cx| {
            let pictures =
                Rc::new(move |file: &FileRef, cx: &App| Files::picture(&pictures, file, cx));
            ChatView::new(pictures, button, window, cx)
        });
        let shop = cx.new(|_| ShopHere::new(frame.clone()));
        let heard = vec![
            cx.subscribe(&view, Self::asked),
            cx.observe(&shop, |this, shop, cx| {
                let shop = shop.read(cx).shop().clone();
                this.view.update(cx, |view, cx| view.set_shop(shop, cx));
            }),
            cx.observe(&files, |this, _, cx| {
                this.view.update(cx, |_, cx| cx.notify())
            }),
            cx.subscribe(&files, |this, _, event, cx| match event {
                FileEvent::Saved => this.say("Saved.", ToastTone::Good, cx),
                FileEvent::Failed => {
                    this.say("Couldn't get this file. Try again.", ToastTone::Bad, cx);
                }
            }),
            cx.observe(&playing, |this, playing, cx| {
                let plays = playing.read(cx).plays();
                this.view.update(cx, |view, cx| view.set_playing(plays, cx));
            }),
            cx.subscribe(&playing, |this, _, event: &PlayEvent, cx| {
                this.files.update(cx, |files, cx| match event.clone() {
                    PlayEvent::OtherKind(file) => files.open(file, cx),
                    PlayEvent::Failed => cx.emit(FileEvent::Failed),
                });
            }),
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
        ];
        Self {
            write: cx.new(|cx| WriteBox::new(frame.clone(), cx)),
            frame,
            who: None,
            at: None,
            at_drawn: false,
            chat: None,
            group: None,
            has_side: false,
            view,
            call,
            files,
            playing,
            shop,
            toasts: cx.new(ToastHolder::new),
            next_toast: 0,
            only_looks,
            in_sight: true,
            oldest: None,
            reading: None,
            stale: false,
            reading_older: None,
            reading_newer: None,
            joining: None,
            finding_row: None,
            seen: None,
            closes: None,
            trouble: None,
            _heard: heard,
        }
    }

    pub fn who(&self) -> Option<&Who> {
        self.who.as_ref()
    }

    /// Opens another chat.
    pub fn open(&mut self, who: Who, cx: &mut Context<Self>) {
        self.open_at(who, None, cx);
    }

    /// Opens another chat at one of its messages, or at its end.
    pub fn open_at(&mut self, who: Who, message: Option<String>, cx: &mut Context<Self>) {
        if self.who.as_ref() == Some(&who) {
            return;
        }
        self.chat = None;
        self.group = None;
        self.turn_to(who, message, cx);
    }

    /// Shows the messages of another chat. What stands around them stays until that was read.
    fn turn_to(&mut self, who: Who, message: Option<String>, cx: &mut Context<Self>) {
        self.who = Some(who);
        self.at = message;
        self.at_drawn = false;
        self.oldest = None;
        self.reading = None;
        self.reading_older = None;
        self.reading_newer = None;
        self.joining = None;
        self.stale = false;
        self.seen = None;
        self.playing.update(cx, |playing, cx| playing.pause(cx));
        self.view.update(cx, |view, cx| view.clear(cx));
        self.tell_box(cx);
        self.read(cx);
    }

    /// Something in WhatsApp changed.
    pub fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let about_it = match (&news.chat, &self.who) {
            (Some(changed), Some(Who::Chat(open))) => changed == open,
            _ => true,
        };
        if news.parts.contains(&Part::Catalog) {
            self.shop.update(cx, ShopHere::read_again);
        }
        let parts = [Part::Chats, Part::Messages, Part::Groups, Part::Payments];
        if about_it && news.parts.iter().any(|part| parts.contains(part)) {
            self.read(cx);
        } else if !about_it && news.parts.contains(&Part::Chats) {
            // Only the chat that stays is named when two become one.
            let joined = self.joined(cx);
            self.joining = Some(cx.spawn(async move |this, cx| {
                if let Some(chat) = joined.await {
                    this.update(cx, |this, cx| this.go_on_in(chat, cx)).ok();
                }
            }));
        }
    }

    /// Another chat with the person of the open one. There is one only when Meta said that two
    /// chats are with the same person: it took in the open one.
    fn joined(&self, cx: &mut Context<Self>) -> Task<Option<String>> {
        let (Some(Who::Chat(open)), Some(chat)) = (&self.who, &self.chat) else {
            return Task::ready(None);
        };
        let (open, number) = (open.clone(), chat.number.clone());
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.zip(chat.phone.clone()).and_then(|(store, phone)| {
            store.whatsapp_ask::<call::WhatsAppChat>(ChatOf::With { number, phone }, cx)
        });
        cx.spawn(async move |_, _| {
            let chat = asked?.await.ok().flatten()?;
            (chat.id != open).then_some(chat.id)
        })
    }

    /// Goes on in the chat that took in the open one.
    fn go_on_in(&mut self, chat: String, cx: &mut Context<Self>) {
        cx.emit(OpenChatEvent::Found(chat.clone().into()));
        self.turn_to(Who::Chat(chat), None, cx);
    }

    /// Whether its newest messages are in sight, where it is a part of something that scrolls.
    pub fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
        if self.in_sight != in_sight {
            self.in_sight = in_sight;
            cx.notify();
        }
    }

    /// Whether something stands at the right of the chat.
    pub fn set_side(&mut self, has_side: bool) {
        self.has_side = has_side;
    }

    /// Whether the messages can still be scrolled this way.
    pub fn scrolls(&self, by: Pixels, cx: &App) -> bool {
        self.view.read(cx).scrolls(by)
    }

    /// Closes the topmost thing that is open in the chat. Returns whether there was one.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.view.update(cx, |view, cx| view.dismiss(cx))
    }

    /// Which part of the chat to read: its newest messages, or while newer ones follow those
    /// that are here, the ones that are here.
    fn part_here(&self, cx: &App) -> (Place, u64) {
        let view = self.view.read(cx);
        let items = view.items();
        let here = items.len() as u64;
        match (&self.at, items.len().checked_sub(1)) {
            (Some(at), None) => (Place::Around(at.clone()), PART),
            (_, Some(last)) if view.has_newer() => {
                // As many before a line as after it, up to the last one here.
                let half = (last / 2).min(MOST as usize / 2);
                let middle = items[last - half].id().to_string();
                (Place::Around(middle), 2 * half as u64)
            }
            _ => (Place::End, here.clamp(PART, MOST)),
        }
    }

    /// Reads the chat and its messages, once at a time.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() || self.reading_newer.is_some() {
            self.stale = true;
            return;
        }
        if let Some(Who::Phone(phone)) = &self.who {
            self.look_for(phone.clone(), cx);
            return;
        }
        let (Some(store), Some(who)) = (self.frame.store(), self.who.clone()) else {
            return;
        };
        let store = store.read(cx);
        let (place, count) = self.part_here(cx);
        let (of, lines) = match who {
            Who::Chat(id) => {
                let part = MessagesOf {
                    chat: id.clone(),
                    place,
                    count,
                };
                let lines = store.whatsapp_ask::<call::WhatsAppMessages>(part, cx);
                (ChatOf::Id(id), lines)
            }
            Who::With(Somebody { phone, number, .. }) => (ChatOf::With { number, phone }, None),
            Who::Phone(_) => return,
        };
        let Some(chat) = store.whatsapp_ask::<call::WhatsAppChat>(of, cx) else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let chat = chat.await;
            let lines = match lines {
                Some(lines) => lines.await.ok(),
                None => None,
            };
            if matches!(chat, Ok(None))
                && let Ok(joined) = this.update(cx, |this, cx| this.joined(cx))
                && let Some(chat) = joined.await
            {
                this.update(cx, |this, cx| this.go_on_in(chat, cx)).ok();
                return;
            }
            let in_group = chat.as_ref().ok().and_then(Option::as_ref);
            let in_group = in_group.filter(|chat| chat.is_group);
            let id = in_group.map(|chat| chat.id.clone());
            let asked = this.update(cx, |this, cx| {
                let store = this.frame.store()?.read(cx);
                store.whatsapp_ask::<call::WhatsAppGroup>(GroupOf { id: id? }, cx)
            });
            let group = match asked.ok().flatten() {
                Some(asked) => asked.await.ok().flatten(),
                None => None,
            };
            this.update(cx, |this, cx| {
                this.reading = None;
                if let Ok(chat) = chat {
                    if group.is_some() {
                        this.group = group;
                    }
                    this.take(chat, lines, cx);
                }
                if std::mem::take(&mut this.stale) {
                    this.read(cx);
                }
            })
            .ok();
        }));
    }

    /// Looks for the newest chat with a phone number, on whichever number of the business. One
    /// that the list leaves out is asked for by number, and somebody new gets one on the
    /// first. Does nothing until the numbers of the business are known.
    fn look_for(&mut self, phone: String, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().map(|store| store.read(cx)) else {
            return;
        };
        let numbers = store.whatsapp().into_iter();
        let numbers = numbers.flat_map(|standing| &standing.numbers);
        let numbers: Vec<String> = numbers.map(|number| number.name.clone()).collect();
        let Some(number) = numbers.first().cloned() else {
            return;
        };
        let newest = chats_with(vec![phone.clone()], 1);
        let Some(newest) = store.whatsapp_ask::<call::WhatsAppChats>(newest, cx) else {
            return;
        };
        let asked = numbers.into_iter().filter_map(|number| {
            let phone = phone.clone();
            store.whatsapp_ask::<call::WhatsAppChat>(ChatOf::With { number, phone }, cx)
        });
        let asked: Vec<_> = asked.collect();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let newest = newest.await;
            let mut found = newest.map(|found| found.rows.into_iter().next().map(|chat| chat.id));
            for chat in asked {
                if !matches!(found, Ok(None)) {
                    break;
                }
                found = chat.await.map(|chat| chat.map(|chat| chat.id));
            }
            this.update(cx, |this, cx| {
                this.reading = None;
                this.who = match found {
                    Ok(Some(chat)) => {
                        cx.emit(OpenChatEvent::Found(chat.clone().into()));
                        Some(Who::Chat(chat))
                    }
                    Ok(None) => Some(Who::With(Somebody {
                        name: String::new(),
                        phone,
                        number,
                    })),
                    Err(_) => return,
                };
                this.stale = false;
                this.read(cx);
            })
            .ok();
        }));
    }

    fn take(&mut self, chat: Option<Chat>, lines: Option<MessagePage>, cx: &mut Context<Self>) {
        if let (Some(Who::With(_)), Some(chat)) = (&self.who, &chat) {
            self.who = Some(Who::Chat(chat.id.clone()));
            self.stale = true;
            cx.emit(OpenChatEvent::Found(chat.id.clone().into()));
        }
        if chat.is_none() && matches!(self.who, Some(Who::With(_))) {
            self.view
                .update(cx, |view, cx| view.set_newest(Vec::new(), 0, cx));
        }
        self.chat = chat;
        self.tell_box(cx);
        self.show(cx);
        let Some(page) = lines else {
            return;
        };
        let opens = self.view.read(cx).items().is_empty();
        if opens && page.lines.is_empty() && self.at.take().is_some() {
            // The message is gone, so the chat opens at its end.
            self.stale = true;
            return;
        }
        let first = page.lines.first().map(id_of);
        let newer = page.more_after;
        let (more, mut items) = (page.more_before, self.items(page));
        if let Some(chat) = &self.chat {
            answer_template(&mut items, chat.calls);
        }
        let newest = items.first().map(ChatItem::id);
        self.view.update(cx, |view, cx| {
            view.set_newest(items, u64::from(more), cx);
            view.set_newer(newer);
            if let Some(at) = self.at.as_ref().filter(|_| opens) {
                view.go_to(at, cx);
            }
        });
        let top = self.view.read(cx).items().first();
        if self.oldest.is_none() || top.map(ChatItem::id) == newest {
            self.oldest = first;
        }
        self.look_at_shop(cx);
        cx.notify();
    }

    /// Has the catalog read for the messages that are here.
    fn look_at_shop(&self, cx: &mut Context<Self>) {
        let Some(chat) = &self.chat else { return };
        let messages: Vec<_> = self.view.read(cx).messages().cloned().collect();
        self.shop
            .update(cx, |shop, cx| shop.look_at(&chat.number, &messages, cx));
    }

    /// Tells the box for writing who it writes to.
    fn tell_box(&self, cx: &mut Context<Self>) {
        let chat = self.chat.clone();
        let new = match &self.who {
            Some(Who::With(new)) => Some(new.clone()),
            _ => None,
        };
        let group = self.group.clone();
        self.write.update(cx, |write, cx| {
            write.set_group(group, cx);
            write.set_chat(chat, new, cx);
        });
    }

    /// What the lines of a page show. A call stands there once it is over.
    fn items(&self, page: MessagePage) -> Vec<ChatItem> {
        let chat = self.chat.as_ref();
        let chat = chat.map(|chat| (chat.person.as_str(), chat.is_group));
        let ((person, group), now) = (chat.unwrap_or_default(), now_secs() as i64);
        let items = page.lines.into_iter().filter_map(|line| match line {
            Line::Message(message) => {
                let message = shown::message(*message, person, group, now);
                Some(ChatItem::Message(Box::new(message)))
            }
            Line::Call(call) => (!call.live).then_some(ChatItem::Call(call)),
        });
        items.collect()
    }

    /// Reads the part of the chat before what is here.
    fn read_older(&mut self, cx: &mut Context<Self>) {
        let asked = match (self.frame.store(), &self.who, &self.oldest) {
            (Some(store), Some(Who::Chat(chat)), Some(oldest)) => {
                let older = MessagesOf {
                    chat: chat.clone(),
                    place: Place::Before(oldest.clone()),
                    count: PART,
                };
                store
                    .read(cx)
                    .whatsapp_ask::<call::WhatsAppMessages>(older, cx)
            }
            _ => None,
        };
        let Some(asked) = asked else {
            self.view.update(cx, |view, _| view.older_failed());
            return;
        };
        self.reading_older = Some(cx.spawn(async move |this, cx| {
            let page = asked.await;
            this.update(cx, |this, cx| {
                let Ok(page) = page else {
                    this.view.update(cx, |view, _| view.older_failed());
                    return;
                };
                if let Some(first) = page.lines.first() {
                    this.oldest = Some(id_of(first));
                }
                let (more, items) = (page.more_before, this.items(page));
                this.view.update(cx, |view, cx| {
                    view.add_older(items, u64::from(more), cx);
                });
                this.look_at_shop(cx);
            })
            .ok();
        }));
    }

    /// Reads the part of the chat after what is here.
    fn read_newer(&mut self, cx: &mut Context<Self>) {
        let last = self.view.read(cx).items().last().map(ChatItem::id);
        let asked = match (self.frame.store(), &self.who, last) {
            // What is being read right now would take the place of what comes.
            (Some(store), Some(Who::Chat(chat)), Some(last)) if self.reading.is_none() => {
                let newer = MessagesOf {
                    chat: chat.clone(),
                    place: Place::After(last.to_string()),
                    count: PART,
                };
                store
                    .read(cx)
                    .whatsapp_ask::<call::WhatsAppMessages>(newer, cx)
            }
            _ => None,
        };
        let Some(asked) = asked else {
            self.view.update(cx, |view, _| view.newer_failed());
            return;
        };
        self.reading_newer = Some(cx.spawn(async move |this, cx| {
            let page = asked.await;
            this.update(cx, |this, cx| {
                this.reading_newer = None;
                match page {
                    Ok(page) => {
                        let (more, items) = (page.more_after, this.items(page));
                        this.view
                            .update(cx, |view, cx| view.add_newer(items, more, cx));
                        this.look_at_shop(cx);
                    }
                    Err(_) => this.view.update(cx, |view, _| view.newer_failed()),
                }
                if std::mem::take(&mut this.stale) {
                    this.read(cx);
                }
            })
            .ok();
        }));
    }
}

/// The id a line of a chat is asked for by.
fn id_of(line: &Line) -> String {
    match line {
        Line::Message(message) => message.id.clone(),
        Line::Call(call) => call.id.clone(),
    }
}

impl OpenChat {
    /// The numbers of the business, or what can be done with them, changed.
    pub fn standing_changed(&mut self, cx: &mut Context<Self>) {
        if matches!(self.who, Some(Who::Phone(_))) {
            self.read(cx);
        }
        self.show(cx);
    }

    /// What keeps the chat from being written in, beside what stands in the chat itself.
    fn find_trouble(&self, cx: &App) -> Option<Trouble> {
        if self.group.as_ref().and_then(group_lock).is_some() {
            return None;
        }
        let (number, until) = match (&self.chat, &self.who) {
            (Some(chat), _) if shown::lock(chat).is_some() => return None,
            (Some(chat), _) => (&chat.number, chat.can_write_until),
            (None, Some(Who::With(new))) => (&new.number, None),
            _ => return None,
        };
        let open = until.is_some_and(|until| until > now_secs() as i64);
        let standing = self.frame.store()?.read(cx).whatsapp()?;
        Trouble::of_chat(standing, number, open)
    }

    /// Shows who the chat is with and what can be done in it now.
    fn show(&mut self, cx: &mut Context<Self>) {
        let now = now_secs() as i64;
        let (head, until, lock) = match (&self.chat, &self.who) {
            (Some(chat), _) => {
                let mut head = shown::head(chat, self.can_call(&chat.number, cx), now);
                if self.only_looks {
                    head.can_call = false;
                    head.has_menu = false;
                }
                if let Some(group) = &self.group {
                    head = group_head(head, group);
                }
                (head, chat.can_write_until, shown::lock(chat))
            }
            (None, Some(Who::With(new))) => (self.new_head(new, cx), None, None),
            _ => (Head::default(), None, None),
        };
        let whom = match (&self.chat, &self.who) {
            (Some(chat), _) => Some(Whom::Chat(Box::new(chat.clone()))),
            (None, Some(Who::With(new))) => Some(Whom::New(new.clone())),
            _ => None,
        };
        self.call.update(cx, |call, cx| call.set_whom(whom, cx));
        self.trouble = self.find_trouble(cx);
        let lock = lock.or_else(|| self.group.as_ref().and_then(group_lock));
        let lock = lock.or_else(|| self.trouble.as_ref().map(shown::trouble_lock));
        let open = until.filter(|until| *until > now && !self.only_looks);
        let is_group = self.chat.as_ref().is_some_and(|chat| chat.is_group);
        let bottom = match lock {
            Some(lock) if !self.only_looks => Bottom::Lock(lock),
            _ if self.who.is_none() => Bottom::Nothing,
            _ => Bottom::Write(self.write.clone().into()),
        };
        let free = open.is_some() && !is_group && matches!(bottom, Bottom::Write(_));
        let ad = self.chat.as_ref().and_then(|chat| chat.ad.clone());
        let pins = self.group.as_ref().zip(self.chat.as_ref());
        let pins = pins.and_then(|(group, chat)| group_pins(group, chat));
        self.view.update(cx, |view, cx| {
            view.set_chat(head, free, bottom, cx);
            view.set_ad(ad, cx);
            view.set_pins(pins, cx);
        });
        self.closes = open.map(|until| {
            cx.spawn(async move |this, cx| {
                let left = Duration::from_secs((until - now).unsigned_abs() + 1);
                cx.background_executor().timer(left).await;
                this.update(cx, |this, cx| this.show(cx)).ok();
            })
        });
    }

    /// The top of a chat with somebody nobody has written to yet.
    fn new_head(&self, new: &Somebody, cx: &App) -> Head {
        let named = !new.name.is_empty() && new.name != new.phone;
        let phone = written_phone(&new.phone);
        let (name, phone) = if named {
            (new.name.clone(), phone)
        } else {
            (phone, String::new())
        };
        Head {
            name: name.into(),
            phone: phone.into(),
            number: new.number.clone().into(),
            can_call: self.can_call(&new.number, cx),
            has_menu: true,
            ..Head::default()
        }
    }

    /// Whether Blank can call from the number of the business with this name.
    fn can_call(&self, number: &str, cx: &App) -> bool {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        standing.is_some_and(|standing| {
            let found = standing.numbers.iter().find(|one| one.name == number);
            found.is_some_and(|number| number.can_call)
        })
    }

    /// Shows one short line over the chat.
    fn say(&mut self, words: impl Into<SharedString>, tone: ToastTone, cx: &mut Context<Self>) {
        let id = self.next_toast;
        self.next_toast = id.wrapping_add(1);
        self.toasts.update(cx, |holder, cx| {
            holder.push(Toast::new(id, words).tone(tone), cx);
        });
    }

    /// Does what somebody asked for in the chat.
    fn asked(&mut self, _: Entity<ChatView>, event: &ChatEvent, cx: &mut Context<Self>) {
        match event.clone() {
            ChatEvent::Older => self.read_older(cx),
            ChatEvent::Newer => self.read_newer(cx),
            ChatEvent::CallBack => self.call.update(cx, CallButton::call_back),
            ChatEvent::GroupInfo => self.press_info(cx),
            ChatEvent::GroupAsked => self.show_info(cx),
            ChatEvent::Block => self.change_person(PersonAction::Block, cx),
            ChatEvent::Unblock => self.change_person(PersonAction::Unblock, cx),
            ChatEvent::Unlock => {
                if let Some(trouble) = &self.trouble {
                    if let Some(help) = &trouble.help {
                        help.open(&self.frame, cx);
                    }
                    return;
                }
                let blocked = self
                    .chat
                    .as_ref()
                    .is_some_and(|chat| chat.blocked_at.is_some());
                let action = if blocked {
                    PersonAction::Unblock
                } else {
                    PersonAction::SamePerson
                };
                self.change_person(action, cx);
            }
            ChatEvent::Again(message) => {
                let message = message.to_string();
                self.run::<SendAgain>(&SendAgain { message }, cx);
            }
            ChatEvent::React(message, emoji) => {
                let mark = MarkMessage {
                    message: message.to_string(),
                    action: if emoji.is_empty() {
                        MarkAction::TakeReactionOff
                    } else {
                        MarkAction::React
                    },
                    emoji: (!emoji.is_empty()).then_some(emoji),
                    days: None,
                };
                self.run::<MarkMessage>(&mark, cx);
            }
            ChatEvent::Reply(message) => self.reply_to(&message, cx),
            ChatEvent::Pin(message, days) => self.pin(&message, Some(days), cx),
            ChatEvent::Unpin(message) => self.pin(&message, None, cx),
            ChatEvent::Open(file) => {
                self.files.update(cx, |files, cx| files.open(file, cx));
            }
            ChatEvent::Play(message, file) => {
                self.playing
                    .update(cx, |playing, cx| playing.press(message, file, cx));
            }
            ChatEvent::AskForPayment(message) => {
                if let Some(chat) = &self.chat {
                    let (chat, order) = (chat.id.clone(), Some(message.to_string()));
                    let place = whatsapp::Place::AskForPayment { chat, order };
                    self.frame.open(place, cx);
                }
            }
            ChatEvent::Order(message, event) => self.change_order(&message, event, cx),
            ChatEvent::OpenOrder(row) => self.frame.open_list(row.list, Some(row.key), cx),
            ChatEvent::WriteTo(person) => {
                let Some(chat) = &self.chat else { return };
                cx.emit(OpenChatEvent::WriteTo(Somebody {
                    name: person.name,
                    phone: person.phone,
                    number: chat.number.clone(),
                }));
            }
            ChatEvent::OpenRow(answers, at) => self.open_row(answers, at, cx),
        }
    }

    fn change_person(&mut self, action: PersonAction, cx: &mut Context<Self>) {
        if let Some(chat) = &self.chat {
            let chat = chat.id.clone();
            self.run::<ChangePerson>(&ChangePerson { chat, action }, cx);
        }
    }

    /// The order that a message asks to be paid: its number, and how it stands.
    fn order_of(&self, id: &str, cx: &App) -> Option<(String, OrderNow)> {
        let mut messages = self.view.read(cx).messages();
        let message = messages.find(|message| message.id == id)?;
        let order = order_in(&message.content)?.order.clone();
        Some((order, message.order.clone()?))
    }

    /// Does what somebody chose for the order that a message asks to be paid.
    fn change_order(&mut self, id: &str, event: OrderEvent, cx: &mut Context<Self>) {
        let (Some((order, now)), Some(chat)) = (self.order_of(id, cx), &self.chat) else {
            return;
        };
        match event {
            OrderEvent::Update(state) => {
                let (frame, chat) = (self.frame.for_dialog(), chat.id.clone());
                let number = order.clone();
                let dialog = cx.new(|cx| UpdateOrder::in_chat(chat, number, now, state, frame, cx));
                let place = whatsapp::Place::UpdateOrder { order };
                self.frame.open_dialog(place, dialog, cx);
            }
            OrderEvent::Refund {
                again,
                amount,
                speed,
            } => {
                let refund = Refund {
                    order: again.unwrap_or(order),
                    amount: Some(amount),
                    speed: Some(speed),
                };
                self.refund(id.to_string(), &refund, cx);
            }
        }
    }

    /// Gives money back for the order of this message. The question about it stays open until
    /// that is on its way, and says what stood in the way.
    fn refund(&mut self, message: String, refund: &Refund, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let refused = send::run::<Refund>(store, refund, cx);
        cx.spawn(async move |this, cx| {
            let refused = refused.await.into_iter().next();
            let why = refused.map(|refusal| SharedString::from(refusal.why));
            this.update(cx, |this, cx| {
                let shown = this
                    .view
                    .update(cx, |view, cx| view.refund_ended(&message, why.clone(), cx));
                match why {
                    Some(why) if !shown => this.say(why, ToastTone::Bad, cx),
                    Some(_) => {}
                    None => this.read(cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Hands the message to the box for writing, to answer it.
    fn reply_to(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let items = self.view.read(cx).items().iter();
        let mut messages = items.filter_map(ChatItem::message);
        let Some(message) = messages.find(|message| message.id == *id) else {
            return;
        };
        let who = match (&self.chat, message.mine) {
            (Some(chat), false) => chat.person.clone().into(),
            _ => "You".into(),
        };
        let quoted = Quoted {
            who,
            words: in_short(&message.content),
            list: false,
        };
        self.write
            .update(cx, |write, cx| write.answer(id.clone(), quoted, cx));
    }

    /// Runs one function of WhatsApp and says what stood in its way. When another chat is open
    /// by then, or none, the name of this one stands before it.
    pub(super) fn run<F: Function>(&mut self, with: &F::With, cx: &mut Context<Self>)
    where
        F::Gives: Send + 'static,
    {
        let Some(store) = self.frame.store() else {
            return;
        };
        let refused = send::run::<F>(store, with, cx);
        let (store, who) = (store.clone(), self.who.clone());
        let chat = self.chat.as_ref();
        let whom = chat.map(|chat| name(&chat.person, chat.phone.as_deref()));
        cx.spawn(async move |this, cx| {
            let refused = refused.await;
            let why = first_why(&refused);
            let here = this.update(cx, |this, cx| {
                if this.who != who {
                    return false;
                }
                if refused.is_empty() {
                    this.read(cx);
                }
                for refusal in refused {
                    this.say(refusal.why, ToastTone::Bad, cx);
                }
                true
            });
            if let (false, Some(why)) = (here.unwrap_or_default(), why) {
                let words = about(&whom.unwrap_or_default(), &why);
                store.update(cx, |_, cx| cx.emit(StoreEvent::NotDone(words)));
            }
        })
        .detach();
    }

    /// Tells the server that somebody here has seen the chat, once for each newest message
    /// or call of theirs that is really on screen.
    fn tell_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.view.read(cx).items();
        let newest = items.iter().rev().find(|item| !item.mine());
        let newest = newest.map(ChatItem::id);
        let (Some(store), Some(Who::Chat(chat))) = (self.frame.store(), &self.who) else {
            return;
        };
        let looks = window.is_window_active() && self.in_sight;
        if !looks || newest.is_none() || newest == self.seen {
            return;
        }
        // Opened at an older message, the newest one may still be out of sight.
        let view = self.view.read(cx);
        let reached = newest.as_ref().is_some_and(|id| view.has_come_to(id));
        if self.at.is_some() && (view.has_newer() || !reached) {
            if !std::mem::replace(&mut self.at_drawn, true) {
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
            return;
        }
        let asked = InChat { chat: chat.clone() };
        let told = store.read(cx).whatsapp_ask::<call::WhatsAppSeen>(asked, cx);
        if let Some(told) = told {
            self.seen = newest;
            told.detach();
        }
    }
}

impl Render for OpenChat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tell_seen(window, cx);
        div()
            .relative()
            .flex()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .child(self.view.clone())
            .child(
                div()
                    .absolute()
                    .bottom(px(16.0))
                    .left(px(16.0))
                    .right(px(16.0))
                    .child(self.toasts.clone()),
            )
    }
}
