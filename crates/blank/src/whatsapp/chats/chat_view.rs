//! The chat at the right: who it is with, and its messages.

use std::rc::Rc;

use blank_whatsapp::{Contact, Content, FileRef};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, ImageSource, IntoElement, ListAlignment, ListState,
    Render, SharedString, Subscription, Window, div, list, prelude::*, px,
};

use super::{
    Around, Bubble, OnPressed, Pressed,
    head::{ChatHead, Head, HeadEvent},
    long_list::{Change, Loaded},
    message::ChatMessage,
    news_line, said,
};
use crate::whatsapp::parts::When;

/// How far beyond the edges messages are measured, so that scrolling meets no surprise.
const OVERDRAW: f32 = 400.0;

/// What the chat tells its owner.
#[derive(Clone, PartialEq)]
pub enum ChatEvent {
    Call,
    Block,
    Unblock,
    /// Send this message again.
    Again(SharedString),
    Open(FileRef),
    WriteTo(Contact),
    Play(SharedString, FileRef),
}

type Pictures = Rc<dyn Fn(&FileRef) -> Option<ImageSource>>;

/// One open chat.
pub struct ChatView {
    head: Entity<ChatHead>,
    messages: Loaded<ChatMessage>,
    list: ListState,
    pictures: Pictures,
    _head: Subscription,
}

impl EventEmitter<ChatEvent> for ChatView {}

impl ChatView {
    pub fn new(pictures: Pictures, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let head = cx.new(|cx| ChatHead::new(window, cx));
        let heard = cx.subscribe(&head, |_, _, event, cx| {
            cx.emit(match event {
                HeadEvent::Call => ChatEvent::Call,
                HeadEvent::Block => ChatEvent::Block,
                HeadEvent::Unblock => ChatEvent::Unblock,
            });
        });
        Self {
            head,
            messages: Loaded::default(),
            list: ListState::new(0, ListAlignment::Bottom, px(OVERDRAW)),
            pictures,
            _head: heard,
        }
    }

    pub fn messages(&self) -> &[ChatMessage] {
        self.messages.rows()
    }

    /// Who the chat is with.
    pub fn set_chat(&mut self, head: Head, cx: &mut Context<Self>) {
        self.head.update(cx, |this, cx| this.set_head(head, cx));
        cx.notify();
    }

    /// Closes what is open over the chat. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.head.update(cx, |head, cx| head.dismiss(cx))
    }

    /// Forgets the messages, for another chat.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.messages = Loaded::default();
        self.list.reset(0);
        cx.notify();
    }

    /// Takes the newest part of the chat, with how many messages are older than it. Whoever
    /// reads further up keeps their place; at the end, the newest message stays in sight.
    pub fn set_newest(&mut self, newest: Vec<ChatMessage>, before: u64, cx: &mut Context<Self>) {
        let changes = self
            .messages
            .read_again(newest, before, |one| one.id.clone());
        for change in changes {
            self.apply(&change);
        }
        cx.notify();
    }

    fn apply(&mut self, change: &Change) {
        self.list.splice(change.rows.clone(), change.count);
    }

    fn pressed(&self, id: SharedString, cx: &mut Context<Self>) -> OnPressed {
        let this = cx.weak_entity();
        Rc::new(move |pressed, _, cx| {
            let event = match pressed {
                Pressed::Open(file) => ChatEvent::Open(file),
                Pressed::WriteTo(person) => ChatEvent::WriteTo(person),
                Pressed::Play(file) => ChatEvent::Play(id.clone(), file),
            };
            this.update(cx, |_, cx| cx.emit(event)).ok();
        })
    }

    fn draw_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(message) = self.messages.rows().get(index).cloned() else {
            return div().into_any_element();
        };
        let last = index + 1 == self.messages.rows().len();
        div()
            .px(px(22.0))
            .pt(px(if index == 0 { 14.0 } else { 6.0 }))
            .when(last, |this| this.pb(px(14.0)))
            .child(self.draw_message(&message, window, cx))
            .into_any_element()
    }

    fn draw_message(
        &self,
        message: &ChatMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Content::System(news) = &message.content {
            return match news_line(news, When::at(message.at)) {
                Some(line) => line.into_any_element(),
                None => div().into_any_element(),
            };
        }
        let id = message.id.clone();
        let around = Around {
            mine: message.mine,
            quoted: message.quoted.clone(),
            played: None,
            picture: &*self.pictures,
            pressed: self.pressed(id.clone(), cx),
        };
        let inside = said(&message.content, &around, window, cx);
        Bubble::new(id.clone(), message.mine, message.time())
            .bare(matches!(message.content, Content::Sticker { .. }))
            .tick(message.tick())
            .reaction(message.reaction())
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
            .children(inside)
            .into_any_element()
    }
}

impl Render for ChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .child(self.head.clone())
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this, index, window, cx| this.draw_row(index, window, cx)),
                )
                .flex_1()
                .min_h_0(),
            )
    }
}
