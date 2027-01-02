//! All chats at the left and the open one at the right.

use std::collections::HashMap;

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ListOf, Part, Standing, WhatsAppNews},
};
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*,
};

use super::{
    ChatList, ListEvent, NARROW_WIDTH, PART, Wanted,
    beside::Beside,
    new_chat_button,
    open_chat::{OpenChat, OpenChatEvent, Who},
    shown,
};
use crate::{
    room::Room,
    whatsapp::{Frame, Place, PlaceView},
};

/// How wide the view has to be for what stands beside the open chat.
const ROOM_BESIDE: f32 = 1000.0;
/// The least room an open chat can be read in. Where a side panel leaves it less, the list
/// gives way until the panel closes.
const CHAT_LEAST: f32 = 320.0;

/// All chats and the open one.
pub struct ChatsView {
    frame: Frame,
    /// Where to go once there is something to open a chat in.
    wanted: Option<Place>,
    parts: Option<Parts>,
    /// The parts of the list that are being read, by their first row.
    reading: HashMap<usize, Task<()>>,
    /// How WhatsApp stood when it was last shown.
    standing: Option<Standing>,
    /// Whether there are groups to choose.
    has_groups: bool,
    looking: Option<Task<()>>,
    /// Whether a side panel stands at the right.
    has_side: bool,
    /// The room the view has beside the sidebar.
    room: Room,
}

/// The two halves of the view. They need a window, so they are made when it is first drawn.
struct Parts {
    list: Entity<ChatList>,
    open: Entity<OpenChat>,
    beside: Entity<Beside>,
    _heard: Vec<Subscription>,
}

impl ChatsView {
    pub fn new(place: Place, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            wanted: Some(place),
            parts: None,
            reading: HashMap::new(),
            standing: None,
            has_groups: false,
            looking: None,
            has_side: false,
            room: Room::new(),
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Parts {
        let list = cx.new(|cx| ChatList::new(window, cx));
        let open = cx.new(|cx| OpenChat::new(self.frame.clone(), false, window, cx));
        let beside = cx.new(|cx| Beside::new(self.frame.clone(), cx));
        let mut heard = vec![
            cx.observe(&open, |this, open, cx| {
                if let Some(parts) = &this.parts {
                    let who = open.read(cx).who().cloned();
                    parts.beside.update(cx, |beside, cx| beside.follow(who, cx));
                }
            }),
            cx.observe(&beside, |_, _, cx| cx.notify()),
            cx.subscribe(&list, Self::listed),
            cx.subscribe(&open, |this, _, event, cx| match event {
                OpenChatEvent::Found(chat) => this.mark(Some(chat.clone()), cx),
                OpenChatEvent::WriteTo(somebody) => {
                    this.show(Who::With(somebody.clone()), cx);
                }
            }),
        ];
        if let Some(store) = self.frame.store() {
            heard.push(cx.observe(store, |this, store, cx| {
                if this.standing.as_ref() != store.read(cx).whatsapp() {
                    this.show_standing(cx);
                }
            }));
        }
        Parts {
            list,
            open,
            beside,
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
            Who::With(_) | Who::Phone(_) => None,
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
            ListEvent::Open(chat) => {
                let chat = chat.to_string();
                if self.has_side {
                    self.move_side(chat.clone(), cx);
                }
                self.show(Who::Chat(chat), cx);
            }
            ListEvent::Changed => self.reading.clear(),
            ListEvent::Read(from) => self.read(*from, cx),
            ListEvent::Back | ListEvent::SendAgain => {}
        }
    }

    /// Lets the panel at the right follow to another group. Nobody else has one.
    fn move_side(&self, chat: String, cx: &mut Context<Self>) {
        let rows = self.parts.as_ref().map(|parts| parts.list.read(cx).rows());
        let mut rows = rows.into_iter().flatten();
        match rows.any(|row| row.group && row.id == chat) {
            true => self.frame.open(Place::GroupInfo { group: chat }, cx),
            false => self.frame.close_side(cx),
        }
    }

    /// Reads the part of the list from the row `from` on.
    fn read(&mut self, from: usize, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let list = parts.list.clone();
        let asked = ListOf {
            find: query(list.read(cx).wanted()),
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

    /// Shows how many chats wait, which numbers there are to choose from, and what can be
    /// done in the open chat.
    fn show_standing(&mut self, cx: &mut Context<Self>) {
        let (Some(parts), Some(store)) = (&self.parts, self.frame.store()) else {
            return;
        };
        self.standing = store.read(cx).whatsapp().cloned();
        let Some(standing) = &self.standing else {
            return;
        };
        let numbers = standing.numbers.iter();
        let numbers = numbers.map(|number| number.name.clone().into()).collect();
        let (waiting, groups) = (standing.counts.not_answered, self.has_groups);
        parts.list.update(cx, |list, cx| {
            list.set_standing(waiting, numbers, groups, cx);
        });
        parts.open.update(cx, |open, cx| open.standing_changed(cx));
    }
}

impl ChatsView {
    /// Tells the list and the chat whether a side panel takes room beside them.
    fn tell_side(&self, cx: &mut Context<Self>) {
        let (Some(parts), has_side) = (&self.parts, self.has_side) else {
            return;
        };
        parts
            .list
            .update(cx, |list, cx| list.set_narrow(has_side, cx));
        parts.open.update(cx, |open, _| open.set_side(has_side));
    }

    /// Looks whether there is any group.
    fn look_for_groups(&mut self, cx: &mut Context<Self>) {
        let wanted = Wanted {
            only_groups: true,
            ..Wanted::default()
        };
        let asked = ListOf {
            find: query(&wanted),
            from: 0,
            count: 1,
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_ask::<call::WhatsAppChats>(asked, cx));
        self.looking = asked.map(|asked| {
            cx.spawn(async move |this, cx| {
                if let Ok(found) = asked.await {
                    this.update(cx, |this, cx| {
                        this.has_groups = found.total > 0;
                        this.show_standing(cx);
                    })
                    .ok();
                }
            })
        });
    }
}

/// What the server is asked for, for what is wanted in the list.
fn query(wanted: &Wanted) -> ListQuery {
    let mut filters = Vec::new();
    let mut keep = |column: &str, value: String| {
        filters.push(Filter {
            column: column.to_string(),
            keep: vec![value],
            from: None,
            to: None,
        });
    };
    if wanted.not_answered {
        keep("waiting", true.to_string());
    }
    if let Some(number) = &wanted.number {
        keep("number", number.to_string());
    }
    if wanted.only_groups {
        keep("is_group", true.to_string());
    }
    ListQuery {
        search: (!wanted.words.is_empty()).then(|| wanted.words.clone()),
        filters,
        ..ListQuery::default()
    }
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
                let who = if chat.starts_with('+') {
                    Who::Phone(chat.clone())
                } else {
                    Who::Chat(chat.clone())
                };
                self.show(who, cx);
            }
            _ => {}
        }
    }

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.has_side = side.is_some();
        self.tell_side(cx);
        cx.notify();
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        if news.parts.contains(&Part::Chats) {
            parts.list.update(cx, |list, cx| list.read_again(cx));
        }
        parts.open.update(cx, |open, cx| open.heard(news, cx));
        if news.parts.contains(&Part::Groups) {
            self.look_for_groups(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.parts.as_ref().is_some_and(|parts| {
            parts.list.update(cx, |list, cx| list.dismiss(cx))
                || parts.open.update(cx, |open, cx| open.dismiss(cx))
        })
    }

    fn open_chat(&self, cx: &App) -> Option<String> {
        match self.parts.as_ref()?.open.read(cx).who()? {
            Who::Chat(id) => Some(id.clone()),
            Who::With(_) | Who::Phone(_) => None,
        }
    }
}

impl Render for ChatsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.parts.is_none() {
            let parts = self.make(window, cx);
            let list = parts.list.clone();
            self.parts = Some(parts);
            self.tell_side(cx);
            self.show_standing(cx);
            self.look_for_groups(cx);
            if let Some(place) = self.wanted.take() {
                self.go(&place, cx);
            }
            list.update(cx, |list, cx| list.read_again(cx));
        }
        let parts = self.parts.as_ref();
        let room = self.room.width(window);
        let has_room = !self.has_side && room >= ROOM_BESIDE;
        let has_list = !self.has_side || room >= NARROW_WIDTH + CHAT_LEAST;
        let list = parts.map(|parts| parts.list.clone());
        let beside = parts.map(|parts| parts.beside.clone());
        let beside = beside.filter(|beside| has_room && !beside.read(cx).is_empty());
        div()
            .relative()
            .flex()
            .size_full()
            .min_h_0()
            .child(self.room.probe(cx.entity().downgrade()))
            .children(list.filter(|_| has_list))
            .children(parts.map(|parts| parts.open.clone()))
            .children(beside)
    }
}
