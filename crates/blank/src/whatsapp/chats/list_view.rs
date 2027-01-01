//! The list of chats at the left: the search and a row for each.

use std::ops::Range;

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    Context, Entity, EventEmitter, IntoElement, Render, SharedString, Subscription,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};

use super::row::{ChatRow, LastLine};
use crate::{
    cloud_file::now_secs,
    whatsapp::parts::{FindEvent, FindField, FindKey, When},
};

/// How wide the list is.
pub const LIST_WIDTH: f32 = 288.0;
/// More chats are asked for when fewer rows than this are left below.
const ROWS_AHEAD: usize = 12;

/// One chat as the list shows it.
#[derive(Clone, PartialEq)]
pub struct ChatLine {
    pub id: SharedString,
    pub name: SharedString,
    /// The name of the number it is on.
    pub number: SharedString,
    /// When something was last said, in seconds since 1970.
    pub at: Option<i64>,
    pub last: LastLine,
    /// Nobody has answered yet.
    pub waiting: bool,
    pub group: bool,
}

/// Which chats somebody wants to see.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub words: String,
}

/// What the list tells its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum ListEvent {
    /// Somebody chose this chat.
    Open(SharedString),
    /// Other chats are wanted now: read the first part again.
    Changed,
    /// The end of what is here comes near: read the next part.
    More,
}

/// The list of chats.
pub struct ChatList {
    find: Entity<FindField>,
    wanted: Wanted,
    rows: Vec<ChatLine>,
    /// How many chats there are in all with what is wanted, once it has been read.
    total: Option<u64>,
    open: Option<SharedString>,
    /// How many rows were here when more were asked for, so that it is asked once.
    asked_at: Option<usize>,
    scroll: UniformListScrollHandle,
    _heard: Subscription,
}

impl EventEmitter<ListEvent> for ChatList {}

impl ChatList {
    /// All chats.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search chats and messages", window, cx));
        let heard = cx.subscribe(&find, Self::searched);
        Self {
            find,
            wanted: Wanted::default(),
            rows: Vec::new(),
            total: None,
            open: None,
            asked_at: None,
            scroll: UniformListScrollHandle::new(),
            _heard: heard,
        }
    }

    pub fn wanted(&self) -> &Wanted {
        &self.wanted
    }

    pub fn rows(&self) -> &[ChatLine] {
        &self.rows
    }

    /// Takes the chats from the row `from` on. What stood there and below goes away.
    pub fn set_rows(
        &mut self,
        from: usize,
        rows: Vec<ChatLine>,
        total: u64,
        cx: &mut Context<Self>,
    ) {
        self.rows.truncate(from);
        self.rows.extend(rows);
        self.total = Some(total);
        self.asked_at = None;
        cx.notify();
    }

    /// Marks the chat at the right.
    pub fn set_open(&mut self, chat: Option<SharedString>, cx: &mut Context<Self>) {
        if self.open != chat {
            self.open = chat;
            cx.notify();
        }
    }

    fn want(&mut self, wanted: Wanted, cx: &mut Context<Self>) {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.scroll = UniformListScrollHandle::new();
            cx.emit(ListEvent::Changed);
            cx.notify();
        }
    }

    fn searched(&mut self, find: Entity<FindField>, event: &FindEvent, cx: &mut Context<Self>) {
        match event {
            FindEvent::Changed => {
                let words = find.read(cx).words(cx).to_string();
                self.want(Wanted { words }, cx);
            }
            FindEvent::Key(FindKey::Enter) => {
                if let Some(first) = self.rows.first() {
                    cx.emit(ListEvent::Open(first.id.clone()));
                }
            }
            FindEvent::Key(FindKey::Up) => self.step(-1, cx),
            FindEvent::Key(FindKey::Down) => self.step(1, cx),
        }
    }

    /// Opens the chat above or below the open one.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let open = self
            .rows
            .iter()
            .position(|row| Some(&row.id) == self.open.as_ref());
        let next = open.map_or(Some(0), |at| at.checked_add_signed(by));
        if let Some((at, row)) = next.and_then(|at| Some((at, self.rows.get(at)?))) {
            self.scroll
                .scroll_to_item(at, gpui::ScrollStrategy::Nearest);
            cx.emit(ListEvent::Open(row.id.clone()));
        }
    }

    fn draw_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<ChatRow> {
        let here = self.rows.len();
        let more = self.total.is_some_and(|total| total > here as u64);
        if more && range.end + ROWS_AHEAD > here && self.asked_at != Some(here) {
            self.asked_at = Some(here);
            cx.emit(ListEvent::More);
        }
        let now = When::at(now_secs() as i64);
        self.rows[range]
            .iter()
            .map(|line| {
                let id = line.id.clone();
                ChatRow::new(line.id.clone(), line.name.clone(), line.last.clone())
                    .searched(self.wanted.words.clone())
                    .time(
                        line.at
                            .map(|at| When::at(at).in_chats(now))
                            .unwrap_or_default(),
                    )
                    .number(line.number.clone())
                    .group(line.group)
                    .waiting(line.waiting)
                    .open(self.open.as_ref() == Some(&line.id))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ListEvent::Open(id.clone()));
                    }))
            })
            .collect()
    }
}

impl Render for ChatList {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let rows = uniform_list(
            "chats",
            self.rows.len(),
            cx.processor(|this, range, _, cx| this.draw_rows(range, cx)),
        );
        let nothing = self.total == Some(0);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(LIST_WIDTH))
            .h_full()
            .min_h_0()
            .border_r_1()
            .border_color(colors.line)
            .child(
                div()
                    .flex_none()
                    .pt(px(12.0))
                    .pb(px(8.0))
                    .pl(px(20.0))
                    .pr(px(12.0))
                    .child(self.find.clone()),
            )
            .map(|this| {
                if nothing {
                    this.child(
                        div()
                            .p(px(20.0))
                            .text_body()
                            .text_color(colors.soft)
                            .child("Nothing found."),
                    )
                } else {
                    this.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .py(px(6.0))
                            .pl(px(8.0))
                            .pr(px(8.0))
                            .child(rows.track_scroll(&self.scroll).size_full()),
                    )
                }
            })
    }
}
