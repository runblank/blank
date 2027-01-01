//! Who is in a group and who wants to join, beside its chat.

use std::time::Duration;

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::{DeleteGroup, Function, SendGroupLink};
use gpui::{
    App, ClipboardItem, Context, Entity, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::over_since;
use crate::whatsapp::{
    Frame, Place, PlaceView,
    chats::Files,
    links::question::{Confirmed, Question},
    parts::ask,
    write::send::run,
};

/// How wide the panel is.
const WIDTH: f32 = 286.0;
/// How wide the picture of the group is.
pub(super) const PICTURE: f32 = 60.0;
/// How long the button says that the link was copied.
const COPIED: Duration = Duration::from_millis(1400);

/// Something in the panel that can be asked about first, or refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    NewLink,
    /// Somebody in the group, or who wants to be, by their id.
    Member(String),
    Delete,
}

/// The side panel of one group.
pub struct GroupInfo {
    /// The group's id.
    pub(super) id: String,
    pub(super) frame: Frame,
    pub(super) group: Option<Group>,
    reading: Option<Task<()>>,
    /// What is under way, such as a new link.
    pub(super) doing: Option<Task<()>>,
    /// What wasn't done the last time, and why.
    pub(super) refused: Option<(Spot, SharedString)>,
    question: Entity<Question>,
    /// What the question is about while it is open.
    asks: Option<Spot>,
    /// Runs while the button says that the link was copied.
    pub(super) copied: Option<Task<()>>,
    /// Where the photo comes from.
    pub(super) files: Entity<Files>,
    _heard: [Subscription; 2],
}

impl GroupInfo {
    pub fn new(group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let question = cx.new(Question::new);
        let files = cx.new(|_| Files::new(frame.store().cloned()).filling(PICTURE, PICTURE));
        let heard = [
            cx.subscribe(&question, |this, _, _: &Confirmed, cx| this.confirmed(cx)),
            cx.observe(&files, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            id: group,
            frame,
            group: None,
            reading: None,
            doing: None,
            refused: None,
            question,
            asks: None,
            copied: None,
            files,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    /// Reads the group. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, id) = (self.frame.clone(), self.id.clone());
        self.reading =
            ask::<call::WhatsAppGroup, _>(&frame, GroupOf { id }, cx, |this, group, cx| {
                if group.is_none() {
                    this.frame.close_side(cx);
                }
                this.group = group;
                cx.notify();
            });
    }

    /// Asks before something is done that can't be taken back.
    pub(super) fn ask(
        &mut self,
        about: Spot,
        words: impl Into<SharedString>,
        button: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.question
            .update(cx, |question, cx| question.ask(words, button, window, cx));
        self.asks = Some(about);
        cx.notify();
    }

    /// The question, to be put after the button it is about.
    pub(super) fn question(&self, about: &Spot) -> Option<Entity<Question>> {
        (self.asks.as_ref() == Some(about)).then(|| self.question.clone())
    }

    fn confirmed(&mut self, cx: &mut Context<Self>) {
        match self.asks.take() {
            Some(Spot::NewLink) => {
                let link = SendGroupLink {
                    group: self.id.clone(),
                    to: Vec::new(),
                    new_link: true,
                };
                self.run::<SendGroupLink>(Spot::NewLink, &link, |_, _| {}, cx);
            }
            Some(Spot::Member(member)) => self.remove(&member, cx),
            Some(Spot::Delete) => {
                let group = DeleteGroup {
                    group: self.id.clone(),
                };
                let done = |this: &mut Self, cx: &mut Context<Self>| this.frame.close_side(cx);
                self.run::<DeleteGroup>(Spot::Delete, &group, done, cx);
            }
            None => {}
        }
    }

    /// Runs a function for the group. What it refuses is said at its button, and otherwise it
    /// goes on with `done`.
    pub(super) fn run<F: Function>(
        &mut self,
        spot: Spot,
        with: &F::With,
        done: fn(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) where
        F::Gives: Send + 'static,
    {
        let Some(store) = self.frame.store().filter(|_| self.doing.is_none()) else {
            return;
        };
        self.refused = None;
        let run = run::<F>(store, with, cx);
        let group = self.id.clone();
        self.doing = Some(cx.spawn(async move |this, cx| {
            let refused = run.await;
            this.update(cx, |this, cx| {
                this.doing = None;
                match refused.into_iter().next() {
                    // Another group may be shown by now.
                    _ if this.id != group => {}
                    Some(refused) => this.refused = Some((spot, refused.why.into())),
                    None => done(this, cx),
                }
                this.read(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Puts the link on the clipboard.
    pub(super) fn copy(&mut self, link: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl PlaceView for GroupInfo {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::GroupInfo { group } = place else {
            return false;
        };
        if self.id != *group {
            self.id = group.clone();
            (self.refused, self.copied) = (None, None);
            self.dismiss(cx);
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Groups) && self.doing.is_none() {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.asks = None;
        self.question.update(cx, |question, cx| question.close(cx))
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.doing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        Some(self.refused.as_ref()?.1.clone())
    }
}

impl Render for GroupInfo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let panel = div()
            .id("group-info")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(WIDTH))
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(colors.line)
            .text_body()
            .text_color(colors.ink);
        let Some(group) = self.group.clone() else {
            return panel;
        };
        let open = over_since(&group).is_none();
        panel
            .child(self.top(&group, open, cx))
            .children(open.then(|| self.link(&group, cx)))
            .children(open.then(|| self.requests(&group, cx)).flatten())
            .child(self.people(&group, open, cx))
            .children(open.then(|| self.end(&group, cx)))
    }
}
