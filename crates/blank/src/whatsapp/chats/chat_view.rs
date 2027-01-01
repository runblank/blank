//! The chat at the right: who it is with, its messages, and what stands at the bottom.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use blank_protocol::whatsapp::{Call, FromAd};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{Contact, Content, FileRef, FlowAnswers, SavedRow};
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, Entity, EventEmitter, FontWeight,
    IntoElement, ListAlignment, ListOffset, ListState, MouseDownEvent, Pixels, Point, Render,
    SharedString, Subscription, Window, div, list, prelude::*, px,
};

use super::{
    Around, Bubble, DayLine, OnPressed, Pressed, Shop,
    ad::{ad_card, row_under_ad},
    call::call_bubble,
    filled::added_to,
    floats::{REACTIONS, reached_popup, reaction_button, way_popup},
    group_line,
    head::{ChatHead, Head, HeadEvent},
    item::ChatItem,
    lock::{Lock, lock_box},
    long_list::{Change, Loaded},
    message::ChatMessage,
    news_line,
    pins::{PIN_FOR, Pin, pin_popup, pin_row},
    said,
};
use crate::{
    cloud_file::now_secs,
    whatsapp::{
        call::button::CallButton,
        parts::{MenuChoice, MenuLine, Pictures, When, popup_frame, pressed_at},
        payments::{
            order::order_in,
            order_card::OrderHere,
            order_menu::{OrderEvent, OrderMenu},
        },
    },
};

/// More messages are asked for when fewer than this are left above or below.
const ROWS_AHEAD: usize = 20;
/// How far beyond the edges messages are measured, so that scrolling meets no surprise.
const OVERDRAW: f32 = 400.0;

/// What the chat tells its owner.
#[derive(Clone, PartialEq)]
pub enum ChatEvent {
    /// The top of what is here comes near: read the part before it.
    Older,
    /// The end of what is here comes near, and the chat goes on: read the part after it.
    Newer,
    Block,
    Unblock,
    /// Show who is in the group, or hide it again.
    GroupInfo,
    /// Show who wants to join the group.
    GroupAsked,
    /// The button of the box that says why nothing can be written.
    Unlock,
    /// Send this message again.
    Again(SharedString),
    /// Put this reaction on the message, or take the one there is away when it is empty.
    React(SharedString, String),
    /// Answer this message.
    Reply(SharedString),
    /// Keep this message over the chat for so many days.
    Pin(SharedString, u32),
    Unpin(SharedString),
    Open(FileRef),
    WriteTo(Contact),
    Play(SharedString, FileRef),
    /// Ask for the payment of the order in this message.
    AskForPayment(SharedString),
    /// Do this with the order that this message asks to be paid.
    Order(SharedString, OrderEvent),
    /// Show the row that an order became.
    OpenOrder(SavedRow),
    /// Show the row that the answers somebody sent at this moment became.
    OpenRow(FlowAnswers, i64),
    /// Call the person, whose call nobody took.
    CallBack,
}

/// What floats at a message.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Floating {
    /// How far it came.
    Way(SharedString),
    Reactions(SharedString),
    /// For how long it is pinned.
    Pin(SharedString),
}

/// What stands at the bottom of a chat.
#[derive(Clone, Default)]
pub enum Bottom {
    #[default]
    Nothing,
    /// The box for writing.
    Write(AnyView),
    /// Why nothing can be written.
    Lock(Lock),
}

/// One open chat.
pub struct ChatView {
    head: Entity<ChatHead>,
    /// Its messages and the calls among them.
    items: Loaded<ChatItem>,
    list: ListState,
    /// The messages have been read.
    read: bool,
    /// The voice messages and calls whose words show.
    told: HashSet<SharedString>,
    /// The buttons of the orders that were shown, by the ids of their messages.
    orders: HashMap<SharedString, (Entity<OrderMenu>, Subscription)>,
    /// Older messages are on their way.
    asked_older: bool,
    /// Newer messages are on their way.
    asked_newer: bool,
    /// Messages can be answered and reacted to now.
    free: bool,
    /// The pinned messages, the newest first, where messages can be pinned.
    pins: Option<Vec<Pin>>,
    bottom: Bottom,
    /// The ad the person came from.
    ad: Option<FromAd>,
    pictures: Pictures,
    /// What the chat knows of the catalog.
    shop: Shop,
    /// The voice message or call that plays and the share of it that has been heard.
    playing: Option<(SharedString, f32)>,
    floating: Option<Floating>,
    /// What the last press outside closed, and where that press was.
    closed: Option<(Floating, Point<Pixels>)>,
    _head: Subscription,
}

impl EventEmitter<ChatEvent> for ChatView {}

impl ChatView {
    pub fn new(
        pictures: Pictures,
        call: Entity<CallButton>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let head = cx.new(|cx| ChatHead::new(pictures.clone(), call, window, cx));
        let heard = cx.subscribe(&head, |_, _, event, cx| {
            cx.emit(match event {
                HeadEvent::Block => ChatEvent::Block,
                HeadEvent::Unblock => ChatEvent::Unblock,
                HeadEvent::Info => ChatEvent::GroupInfo,
                HeadEvent::Asked => ChatEvent::GroupAsked,
            });
        });
        Self {
            head,
            items: Loaded::default(),
            list: ListState::new(0, ListAlignment::Bottom, px(OVERDRAW)),
            read: false,
            told: HashSet::new(),
            orders: HashMap::new(),
            asked_older: false,
            asked_newer: false,
            free: false,
            pins: None,
            bottom: Bottom::Nothing,
            ad: None,
            pictures,
            shop: Shop::default(),
            playing: None,
            floating: None,
            closed: None,
            _head: heard,
        }
    }

    pub fn items(&self) -> &[ChatItem] {
        self.items.rows()
    }

    pub fn messages(&self) -> impl DoubleEndedIterator<Item = &ChatMessage> {
        self.items().iter().filter_map(ChatItem::message)
    }

    /// Whether the messages can still be scrolled this way: up when `by` is more than zero.
    pub fn scrolls(&self, by: Pixels) -> bool {
        let above = -self.list.scroll_px_offset_for_scrollbar().y;
        let all = self.list.max_offset_for_scrollbar().y;
        match by > px(0.0) {
            true => above > px(0.5),
            false => above < all - px(0.5),
        }
    }

    /// Who the chat is with, whether its messages can be answered, and what stands below them.
    pub fn set_chat(&mut self, head: Head, free: bool, bottom: Bottom, cx: &mut Context<Self>) {
        self.head.update(cx, |this, cx| this.set_head(head, cx));
        self.free = free;
        self.bottom = bottom;
        cx.notify();
    }

    /// The pinned messages, the newest first. `None` where no message can be pinned.
    pub fn set_pins(&mut self, pins: Option<Vec<Pin>>, cx: &mut Context<Self>) {
        self.pins = pins;
        cx.notify();
    }

    /// Takes what the chat knows of the catalog.
    pub fn set_shop(&mut self, shop: Shop, cx: &mut Context<Self>) {
        self.shop = shop;
        cx.notify();
    }

    /// The ad the person came from, which stands over the first thing they wrote.
    pub fn set_ad(&mut self, ad: Option<FromAd>, cx: &mut Context<Self>) {
        if self.ad != ad {
            self.ad = ad;
            self.list.remeasure();
            cx.notify();
        }
    }

    /// The ad, when it stands over the message at `index`.
    fn ad_over(&self, index: usize, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let ad = self.ad.as_ref()?;
        let row = row_under_ad(ad, self.items.rows(), self.items.has_older())?;
        let picture = ad
            .picture
            .as_ref()
            .and_then(|file| (self.pictures)(file, cx));
        (row == index).then(|| ad_card(ad, picture, cx))
    }

    /// Forgets the messages, for another chat.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.items = Loaded::default();
        self.list.reset(0);
        self.read = false;
        self.told.clear();
        self.orders.clear();
        self.asked_older = false;
        self.asked_newer = false;
        self.floating = None;
        self.playing = None;
        cx.notify();
    }

    /// Takes the newest part of the chat, with how much is older than it. Whoever
    /// reads further up keeps their place; at the end, the newest one stays in sight.
    pub fn set_newest(&mut self, newest: Vec<ChatItem>, before: u64, cx: &mut Context<Self>) {
        let changes = self.items.read_again(newest, before, ChatItem::id);
        for change in changes {
            self.apply(&change);
        }
        self.read = true;
        cx.notify();
    }

    /// Puts what is older above what is here.
    pub fn add_older(&mut self, older: Vec<ChatItem>, before: u64, cx: &mut Context<Self>) {
        let change = self.items.add_older(older, before, ChatItem::id);
        self.apply(&change);
        self.asked_older = false;
        cx.notify();
    }

    /// Whether there are newer messages than the last one here.
    pub fn has_newer(&self) -> bool {
        self.items.has_newer()
    }

    pub fn set_newer(&mut self, newer: bool) {
        self.items.set_newer(newer);
    }

    /// Puts what is newer below what is here. `more` says whether there is more after it.
    pub fn add_newer(&mut self, newer: Vec<ChatItem>, more: bool, cx: &mut Context<Self>) {
        let change = self.items.add_newer(newer, more, ChatItem::id);
        self.apply(&change);
        self.asked_newer = false;
        cx.notify();
    }

    /// Newer messages could not be read; they are asked for again with the next scroll.
    pub fn newer_failed(&mut self) {
        self.asked_newer = false;
    }

    /// Scrolls to one message.
    pub fn go_to(&mut self, message: &str, cx: &mut Context<Self>) {
        let mut items = self.items().iter();
        if let Some(item_ix) = items.position(|item| item.id() == message) {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.0),
            });
            cx.notify();
        }
    }

    /// Whether somebody has scrolled as far down as to this message or call.
    pub fn has_come_to(&self, id: &SharedString) -> bool {
        let mut items = self.items().iter();
        let at = items.position(|item| item.id() == *id);
        at.is_some_and(|at| self.list.item_is_below_viewport(at) == Some(false))
    }

    /// Older messages could not be read; they are asked for again with the next scroll.
    pub fn older_failed(&mut self) {
        self.asked_older = false;
    }

    /// Goes to the newest message.
    pub fn to_end(&mut self, cx: &mut Context<Self>) {
        self.list.scroll_to_end();
        cx.notify();
    }

    /// The voice message that plays now and the share of it that has been heard.
    pub fn set_playing(&mut self, playing: Option<(SharedString, f32)>, cx: &mut Context<Self>) {
        self.playing = playing;
        cx.notify();
    }

    /// Closes what floats over the chat. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let orders = self.orders.values();
        let at_order = orders.filter(|(menu, _)| menu.update(cx, OrderMenu::dismiss));
        let floating = at_order.count() > 0 || self.floating.take().is_some();
        cx.notify();
        floating || self.head.update(cx, |head, cx| head.dismiss(cx))
    }

    /// Tells the order of a message what stood in the way of its refund, if anything did.
    /// Returns whether somebody can read it there.
    pub fn refund_ended(
        &self,
        message: &str,
        refused: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> bool {
        let order = self.orders.get(message).map(|(menu, _)| menu);
        order.is_some_and(|menu| menu.update(cx, |menu, cx| menu.refund_ended(refused, cx)))
    }

    fn apply(&mut self, change: &Change) {
        self.list.splice(change.rows.clone(), change.count);
        // A day line may come or go above the message that follows.
        let next = change.rows.start + change.count;
        if next < self.list.item_count() {
            self.list.remeasure_items(next..next + 1);
        }
    }

    fn float(&mut self, floating: Floating, click: &ClickEvent, cx: &mut Context<Self>) {
        let closed = self.closed.take();
        let same_press = closed
            .is_some_and(|(closed, place)| closed == floating && pressed_at(click) == Some(place));
        self.floating = (!same_press).then_some(floating);
        cx.notify();
    }

    fn close_floating(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.closed = self.floating.take().map(|closed| (closed, press.position));
        cx.notify();
    }

    fn reactions(&self, message: &ChatMessage, cx: &mut Context<Self>) -> AnyElement {
        let chosen = message.our_reaction();
        popup_frame(cx)
            .flex()
            .p(px(6.0))
            .children(REACTIONS.iter().enumerate().map(|(index, emoji)| {
                let (id, on) = (message.id.clone(), chosen == Some(*emoji));
                reaction_button(index, emoji, on, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.floating = None;
                        let emoji = if on { String::new() } else { emoji.to_string() };
                        cx.emit(ChatEvent::React(id.clone(), emoji));
                        cx.notify();
                    },
                ))
            }))
            .on_mouse_down_out(cx.listener(Self::close_floating))
            .into_any_element()
    }

    /// The pinned messages under the top of the chat.
    fn band(&self, cx: &mut Context<Self>) -> Option<Div> {
        let pins = self.pins.as_ref().filter(|pins| !pins.is_empty())?;
        let colors = cx.theme().colors;
        let band = div()
            .flex()
            .flex_col()
            .flex_none()
            .border_b_1()
            .border_color(colors.line)
            .bg(colors.band)
            .text_size(px(13.0))
            .line_height(px(20.0));
        Some(band.children(pins.iter().enumerate().map(|(index, pin)| {
            let id = pin.message.clone();
            let unpin = Button::new(format!("unpin-{id}"), "Unpin");
            let unpin = unpin.on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(ChatEvent::Unpin(id.clone()));
            }));
            pin_row(pin, index == 0, unpin, cx)
        })))
    }

    /// For how long to pin a message.
    fn pin_choices(&self, id: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let pinned = self.pins.as_ref().map_or(0, Vec::len);
        let choices = PIN_FOR.map(|(days, words)| {
            let id = id.clone();
            MenuLine::Choice(MenuChoice::new(words, words))
                .draw(false, cx)
                .id(words)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.floating = None;
                    cx.emit(ChatEvent::Pin(id.clone(), days));
                    cx.notify();
                }))
        });
        pin_popup(pinned, cx)
            .children(choices)
            .on_mouse_down_out(cx.listener(Self::close_floating))
            .into_any_element()
    }

    /// Shows what was said in a voice message or a call, or hides it again.
    fn tell(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if !self.told.remove(id) {
            self.told.insert(id.clone());
        }
        let mut items = self.items.rows().iter();
        if let Some(at) = items.position(|item| item.id() == *id) {
            self.list.remeasure_items(at..at + 1);
        }
        cx.notify();
    }

    fn pressed(&self, id: SharedString, at: i64, cx: &mut Context<Self>) -> OnPressed {
        let this = cx.weak_entity();
        Rc::new(move |pressed, _, cx| {
            let event = match pressed {
                Pressed::Open(file) => ChatEvent::Open(file),
                Pressed::WriteTo(person) => ChatEvent::WriteTo(person),
                Pressed::Play(file) => ChatEvent::Play(id.clone(), file),
                Pressed::AskForPayment => ChatEvent::AskForPayment(id.clone()),
                Pressed::OpenOrder(row) => ChatEvent::OpenOrder(row),
                Pressed::OpenRow(answers) => ChatEvent::OpenRow(answers, at),
                Pressed::CallBack => ChatEvent::CallBack,
                Pressed::Tell => {
                    this.update(cx, |this, cx| this.tell(&id, cx)).ok();
                    return;
                }
            };
            this.update(cx, |_, cx| cx.emit(event)).ok();
        })
    }

    /// The order that a message asks to be paid, with the button for what can be done with it.
    fn order_here(&mut self, message: &ChatMessage, cx: &mut Context<Self>) -> Option<OrderHere> {
        let (now, asked) = (message.order.clone()?, order_in(&message.content)?);
        let id = message.id.clone();
        let (menu, _) = self.orders.entry(id.clone()).or_insert_with(|| {
            let menu = OrderMenu::new(&asked.order, asked.total.clone(), now.clone());
            let menu = cx.new(|_| menu);
            let heard = cx.subscribe(&menu, move |_, _, event, cx| {
                cx.emit(ChatEvent::Order(id.clone(), event.clone()));
            });
            (menu, heard)
        });
        menu.update(cx, |menu, cx| menu.set_now(&now, cx));
        let menu = menu.clone().into();
        Some(OrderHere { now, menu })
    }

    /// The day line above the message at `index`, when a day begins with it.
    fn day_line(&self, index: usize, cx: &Context<Self>) -> Option<DayLine> {
        let rows = self.items.rows();
        let now = When::at(now_secs() as i64);
        let day = |index: usize| {
            let item: Option<&ChatItem> = rows.get(index);
            item.map(|item| When::at(item.at()).day_line(now))
        };
        let begins = match index.checked_sub(1) {
            Some(before) => day(before) != day(index),
            None => !self.items.has_older(),
        };
        let number = self.head.read(cx).head().number.clone();
        begins
            .then(|| day(index))
            .flatten()
            .map(|day| DayLine::new(day, number))
    }

    fn draw_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if index < ROWS_AHEAD && self.items.has_older() && !self.asked_older {
            self.asked_older = true;
            cx.emit(ChatEvent::Older);
        }
        let near_end = index + ROWS_AHEAD >= self.items().len();
        if near_end && self.has_newer() && !self.asked_newer {
            self.asked_newer = true;
            cx.emit(ChatEvent::Newer);
        }
        let day = self.day_line(index, cx);
        let Some(item) = self.items.rows().get(index).cloned() else {
            return div().into_any_element();
        };
        let last = index + 1 == self.items.rows().len();
        div()
            .px(px(22.0))
            // The day line has room of its own above it, which the first one doesn't need.
            .pt(px(match (index, &day) {
                (0, Some(_)) => 4.0,
                (0, None) => 14.0,
                _ => 6.0,
            }))
            .when(last, |this| this.pb(px(14.0)))
            .children(day.map(|day| div().pb(px(6.0)).child(day)))
            .children(
                self.ad_over(index, cx)
                    .map(|ad| div().pb(px(6.0)).child(ad)),
            )
            .child(match &item {
                ChatItem::Message(message) => self.draw_message(message, window, cx),
                ChatItem::Call(call) => self.draw_call(call, cx),
            })
            .into_any_element()
    }

    fn draw_call(&self, call: &Call, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(&call.id);
        let pressed = self.pressed(id.clone(), call.at, cx);
        let head = self.head.read(cx).head();
        call_bubble(
            call,
            head.can_call && !head.blocked,
            self.played(&id),
            self.told.contains(&id),
            &pressed,
            cx,
        )
        .into_any_element()
    }

    /// The share of a sound that was heard, while it plays.
    fn played(&self, id: &SharedString) -> Option<f32> {
        let playing = self.playing.as_ref().filter(|(playing, _)| playing == id);
        playing.map(|(_, share)| *share)
    }

    fn draw_message(
        &mut self,
        message: &ChatMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let at = When::at(message.at);
        match &message.content {
            Content::System(news) => return news_line(news, at).into_any_element(),
            Content::GroupNews(news) => {
                return match group_line(news, at) {
                    Some(line) => line.into_any_element(),
                    None => div().into_any_element(),
                };
            }
            _ => {}
        }
        let order = self.order_here(message, cx);
        let id = message.id.clone();
        let pressed = self.pressed(id.clone(), message.at, cx);
        let around = Around {
            mine: message.mine,
            quoted: message.quoted.clone(),
            played: self.played(&id),
            transcript: message
                .transcript
                .clone()
                .map(|words| (words, self.told.contains(&id))),
            shop: &self.shop,
            call_answer: message.call_answer(),
            order,
            page: message.page.as_ref(),
            note: message.note.clone(),
            picture: &|file| (self.pictures)(file, cx),
            pressed,
        };
        let inside = said(&message.content, &around, window, cx);
        let beside_time = match &message.content {
            Content::FlowAnswer(filled) => Some(added_to(filled, &around, cx)),
            _ => None,
        };
        let way = Floating::Way(id.clone());
        let reactions = Floating::Reactions(id.clone());
        let way_open = (self.floating.as_ref() == Some(&way)).then(|| {
            let voice = matches!(message.content, Content::Voice { .. });
            match &message.reached {
                Some(reached) => reached_popup(reached, cx),
                None => way_popup(&message.way, voice, cx),
            }
            .on_mouse_down_out(cx.listener(Self::close_floating))
            .into_any_element()
        });
        let reactions_open =
            (self.floating.as_ref() == Some(&reactions)).then(|| self.reactions(message, cx));
        let free = self.free && message.is_here();
        let pin = Floating::Pin(id.clone());
        let pin_open = (self.floating.as_ref() == Some(&pin)).then(|| self.pin_choices(&id, cx));
        let can_pin = self.pins.as_ref().is_some_and(|pins| {
            message.is_here() && pins.iter().all(|pinned| pinned.message != message.id)
        });
        Bubble::new(id.clone(), message.mine, message.time())
            .bare(matches!(message.content, Content::Sticker { .. }))
            .tick(message.tick())
            .reaction(message.reaction())
            .beside_time(beside_time)
            .under_time(way_open)
            .under_react(reactions_open)
            .under_pin(pin_open)
            .when(message.tick().is_some(), |this| {
                this.on_ticks(
                    cx.listener(move |this, click, _, cx| this.float(way.clone(), click, cx)),
                )
            })
            .when_some(message.way.wrong.clone(), |this, wrong| {
                let id = id.clone();
                let this = this.wrong(wrong.words);
                let this = match wrong.again {
                    Some(label) => this.wrong_button(
                        label,
                        cx.listener(move |_, _, _, cx| cx.emit(ChatEvent::Again(id.clone()))),
                    ),
                    None => this,
                };
                match wrong.later {
                    Some(later) => this.later(later),
                    None => this,
                }
            })
            .when(free && !message.mine, |this| {
                this.on_react(cx.listener(move |this, click, _, cx| {
                    this.float(reactions.clone(), click, cx);
                }))
            })
            .when(free, |this| {
                this.on_reply(cx.listener(move |_, _, _, cx| cx.emit(ChatEvent::Reply(id.clone()))))
            })
            .when(can_pin, |this| {
                this.on_pin(
                    cx.listener(move |this, click, _, cx| this.float(pin.clone(), click, cx)),
                )
            })
            .children((!message.who.is_empty()).then(|| wrote(message.who.clone(), cx)))
            .children(inside)
            .into_any_element()
    }
}

/// Who wrote a message in a group, over its words.
fn wrote(name: SharedString, cx: &App) -> Div {
    div()
        .mb(px(1.0))
        .text_size(px(12.0))
        .line_height(px(16.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().colors.wait)
        .child(name)
}

impl Render for ChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bottom = match &self.bottom {
            Bottom::Nothing => None,
            Bottom::Write(view) => Some(view.clone().into_any_element()),
            Bottom::Lock(lock) => {
                let button = lock.button.clone().map(|words| {
                    Button::new("unlock", words)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Unlock)))
                });
                Some(lock_box(lock, button, cx).into_any_element())
            }
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .child(self.head.clone())
            .children(self.band(cx))
            .child(if self.read && self.items().is_empty() {
                // Nobody has written yet. The day line says which number it is on.
                let today = When::at(now_secs() as i64);
                let number = self.head.read(cx).head().number.clone();
                let line = DayLine::new(today.day_line(today), number);
                div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .flex_1()
                    .min_h_0()
                    .pb(px(14.0))
                    .px(px(22.0))
                    .child(line)
                    .into_any_element()
            } else {
                list(
                    self.list.clone(),
                    cx.processor(|this, index, window, cx| this.draw_row(index, window, cx)),
                )
                .flex_1()
                .min_h_0()
                .into_any_element()
            })
            .children(bottom)
    }
}
