//! The list of chats at the left: the search, which chats are shown, and a row for each.

use std::ops::Range;

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, IntoElement, Render, SharedString, Stateful,
    Subscription, UniformListScrollHandle, Window, div, prelude::*, px, svg, uniform_list,
};

use super::{
    kept::Kept,
    row::{ChatRow, LastLine},
};
use crate::{
    cloud_file::now_secs,
    whatsapp::parts::{
        FindEvent, FindField, FindKey, Menu, MenuChoice, MenuEvent, MenuLine, When, amount::count,
    },
};

/// How wide the list is.
pub const LIST_WIDTH: f32 = 288.0;
/// How wide it is beside a side panel.
pub const NARROW_WIDTH: f32 = 262.0;
/// The keys of the menu that are not a number. A number's key is its name after a `#`.
const ALL_NUMBERS: &str = "all";
const GROUPS: &str = "groups";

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
    pub not_answered: bool,
    pub number: Option<SharedString>,
    pub only_groups: bool,
}

/// The people a campaign did not reach for one reason, shown instead of all chats.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Missed {
    /// The name of the campaign.
    pub campaign: SharedString,
    /// How many there are and why, such as the ones Meta held back.
    pub why: SharedString,
    /// How many of them it can be sent to again.
    pub again: u64,
    /// Why it can't be sent again yet.
    pub later: Option<SharedString>,
}

/// What the list tells its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum ListEvent {
    /// Somebody chose this chat.
    Open(SharedString),
    /// Other chats are wanted now, so what is still on its way is not.
    Changed,
    /// Read the part of the list from this row on.
    Read(usize),
    /// Back to the campaign.
    Back,
    /// Send the campaign again to the people it did not reach.
    SendAgain,
}

/// The list of chats.
pub struct ChatList {
    find: Entity<FindField>,
    menu: Entity<Menu>,
    wanted: Wanted,
    missed: Option<Missed>,
    rows: Kept<ChatLine>,
    not_answered: u64,
    numbers: Vec<SharedString>,
    has_groups: bool,
    /// A side panel takes room, so the list gives up some and its tabs.
    narrow: bool,
    open: Option<SharedString>,
    /// The open chat still has to be brought into sight.
    out_of_sight: bool,
    scroll: UniformListScrollHandle,
    _heard: [Subscription; 2],
}

impl EventEmitter<ListEvent> for ChatList {}

impl ChatList {
    /// All chats.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_search("Search chats and messages", window, cx)
    }

    /// The people a campaign did not reach.
    pub fn of_missed(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut list = Self::with_search("Search name or number", window, cx);
        list.missed = Some(Missed::default());
        list
    }

    fn with_search(words: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new(words, window, cx));
        let menu = cx.new(|cx| Menu::new(29.0, window, cx));
        let heard = [
            cx.subscribe(&find, Self::searched),
            cx.subscribe(&menu, Self::chose),
        ];
        Self {
            find,
            menu,
            wanted: Wanted::default(),
            missed: None,
            rows: Kept::default(),
            not_answered: 0,
            numbers: Vec::new(),
            has_groups: false,
            narrow: false,
            open: None,
            out_of_sight: false,
            scroll: UniformListScrollHandle::new(),
            _heard: heard,
        }
    }

    pub fn wanted(&self) -> &Wanted {
        &self.wanted
    }

    pub fn rows(&self) -> &[ChatLine] {
        self.rows.rows()
    }

    /// Takes the part of the list from the row `from` on.
    pub fn set_rows(
        &mut self,
        from: usize,
        rows: Vec<ChatLine>,
        total: u64,
        cx: &mut Context<Self>,
    ) {
        self.rows.take(from, rows, total);
        if from == 0 {
            self.bring_open();
        }
        cx.notify();
    }

    /// The part of the list from the row `from` on could not be read.
    pub fn read_failed(&mut self, from: usize) {
        self.rows.failed(from);
    }

    /// Chats changed: reads again what shows, and the rest when it shows.
    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        self.rows.grow_old();
        if self.rows().is_empty() {
            self.read(0..0, cx);
        }
        cx.notify();
    }

    fn read(&mut self, shown: Range<usize>, cx: &mut Context<Self>) {
        for from in self.rows.missing(shown) {
            cx.emit(ListEvent::Read(from));
        }
    }

    /// How many chats nobody has answered, the numbers, and whether there are groups.
    pub fn set_standing(
        &mut self,
        not_answered: u64,
        numbers: Vec<SharedString>,
        has_groups: bool,
        cx: &mut Context<Self>,
    ) {
        self.not_answered = not_answered;
        self.numbers = numbers;
        self.has_groups = has_groups;
        cx.notify();
    }

    /// Gives up room for a side panel, or takes it back.
    pub fn set_narrow(&mut self, narrow: bool, cx: &mut Context<Self>) {
        if self.narrow != narrow {
            self.narrow = narrow;
            cx.notify();
        }
    }

    /// Which campaign did not reach these people, and why.
    pub fn set_missed(&mut self, missed: Missed, cx: &mut Context<Self>) {
        self.missed = Some(missed);
        cx.notify();
    }

    /// Marks the chat at the right.
    pub fn set_open(&mut self, chat: Option<SharedString>, cx: &mut Context<Self>) {
        if self.open != chat {
            self.open = chat;
            self.out_of_sight = true;
            self.bring_open();
            cx.notify();
        }
    }

    /// Brings the open chat into sight once, when it is among the chats that are here.
    fn bring_open(&mut self) {
        if !self.out_of_sight {
            return;
        }
        let mut rows = self.rows().iter();
        if let Some(at) = rows.position(|row| Some(&row.id) == self.open.as_ref()) {
            self.scroll
                .scroll_to_item(at, gpui::ScrollStrategy::Nearest);
            self.out_of_sight = false;
        }
    }

    /// Closes what the list has open itself. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.read(cx).is_open();
        if open {
            self.menu.update(cx, |menu, cx| menu.close(cx));
        }
        open
    }

    fn want(&mut self, wanted: Wanted, cx: &mut Context<Self>) {
        if self.wanted != wanted {
            self.wanted = wanted;
            self.scroll = UniformListScrollHandle::new();
            self.rows.want_others();
            cx.emit(ListEvent::Changed);
            self.read(0..0, cx);
            cx.notify();
        }
    }

    fn searched(&mut self, find: Entity<FindField>, event: &FindEvent, cx: &mut Context<Self>) {
        match event {
            FindEvent::Changed => {
                let words = find.read(cx).words(cx).to_string();
                self.want(
                    Wanted {
                        words,
                        ..self.wanted.clone()
                    },
                    cx,
                );
            }
            FindEvent::Key(FindKey::Enter) => {
                if let Some(first) = self.rows().first() {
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
            .rows()
            .iter()
            .position(|row| Some(&row.id) == self.open.as_ref());
        let next = open.map_or(Some(0), |at| at.checked_add_signed(by));
        if let Some(row) = next.and_then(|at| self.rows().get(at)) {
            cx.emit(ListEvent::Open(row.id.clone()));
        }
    }

    fn chose(&mut self, _: Entity<Menu>, event: &MenuEvent, cx: &mut Context<Self>) {
        let MenuEvent::Taken(key) = event;
        let number = key
            .strip_prefix('#')
            .map(|name| SharedString::from(name.to_string()));
        let wanted = Wanted {
            number,
            only_groups: key == GROUPS,
            ..self.wanted.clone()
        };
        self.want(wanted, cx);
    }

    fn choices(&self) -> Vec<MenuLine> {
        let all = self.wanted.number.is_none() && !self.wanted.only_groups;
        let mut lines = vec![MenuLine::Choice(
            MenuChoice::new(ALL_NUMBERS, "All numbers").chosen(all),
        )];
        lines.extend(self.numbers.iter().map(|name| {
            let chosen = self.wanted.number.as_ref() == Some(name);
            MenuLine::Choice(MenuChoice::new(format!("#{name}"), name.clone()).chosen(chosen))
        }));
        if self.has_groups {
            lines.push(MenuLine::Separator);
            let groups = MenuChoice::new(GROUPS, "Only groups").chosen(self.wanted.only_groups);
            lines.push(MenuLine::Choice(groups));
        }
        lines
    }

    /// The way back to the campaign, its name and why it did not reach these people.
    fn campaign(missed: &Missed, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .pt(px(10.0))
            .pl(px(12.0))
            .pr(px(14.0))
            .child(
                Button::new("back", "Back to the campaign")
                    .quiet()
                    .icon_only(icons::ARROW_LEFT)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ListEvent::Back))),
            )
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .line_height(px(20.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(missed.campaign.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(cx.theme().colors.soft)
                            .child(missed.why.clone()),
                    ),
            )
    }

    /// The button that sends the campaign again, and since when it can.
    fn send_again(missed: &Missed, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let part = div().flex_none().border_b_1().border_color(colors.line);
        if missed.again == 0 {
            return part.h(px(5.0));
        }
        part.flex()
            .flex_col()
            .pl(px(20.0))
            .pr(px(12.0))
            .pb(px(10.0))
            .child(
                Button::new("again", format!("Send again to {}", count(missed.again)))
                    .plain()
                    .disabled(missed.later.is_some())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ListEvent::SendAgain))),
            )
            .children(missed.later.clone().map(|later| {
                div()
                    .mt(px(7.0))
                    .line_height(px(17.0))
                    .text_color(colors.soft)
                    .child(later)
            }))
    }

    /// All or only what nobody has answered, and the number at the right.
    fn tabs(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let not_answered = self.wanted.not_answered;
        let shown = if self.wanted.only_groups {
            "Only groups".into()
        } else {
            self.wanted.number.clone().unwrap_or("All numbers".into())
        };
        let tab = |id: &'static str, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .h_full()
                .text_color(if on { colors.ink } else { colors.soft })
                .border_b_2()
                .border_color(if on {
                    colors.ink
                } else {
                    gpui::transparent_black()
                })
                .hover(|style| style.text_color(colors.ink))
                .cursor_pointer()
        };
        div()
            .flex()
            .flex_none()
            .gap(px(18.0))
            .h(px(29.0))
            .px(px(18.0))
            .border_b_1()
            .border_color(colors.line)
            .text_size(px(13.0))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .child(self.show_tab(tab("all", !not_answered).child("All"), false, cx))
            .child(
                self.show_tab(tab("not-answered", not_answered), true, cx)
                    .child("Not answered")
                    .when(self.not_answered > 0, |this| {
                        this.child(
                            div()
                                .ml(px(5.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.wait)
                                .child(count(self.not_answered)),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .ml_auto()
                    .child(
                        tab("number", false)
                            .items_center()
                            .gap(px(4.0))
                            .h(px(20.0))
                            .border_b_0()
                            .child(div().min_w_0().truncate().child(shown))
                            .child(
                                svg()
                                    .data(icons::CHEVRON_DOWN)
                                    .flex_none()
                                    .size(px(13.0))
                                    .text_color(colors.soft),
                            )
                            .on_click(cx.listener(|this, click, window, cx| {
                                let lines = this.choices();
                                this.menu
                                    .update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
                            })),
                    )
                    .child(self.menu.clone()),
            )
    }

    fn show_tab(
        &self,
        tab: Stateful<Div>,
        not_answered: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        tab.on_click(cx.listener(move |this, _, _, cx| {
            let wanted = Wanted {
                not_answered,
                ..this.wanted.clone()
            };
            this.want(wanted, cx);
        }))
    }

    fn draw_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<ChatRow> {
        self.read(range.clone(), cx);
        let now = When::at(now_secs() as i64);
        self.rows()[range]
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
            self.rows().len(),
            cx.processor(|this, range, _, cx| this.draw_rows(range, cx)),
        );
        let nothing = self.rows.total() == Some(0);
        let missed = self.missed.clone();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(if self.narrow {
                NARROW_WIDTH
            } else {
                LIST_WIDTH
            }))
            .h_full()
            .min_h_0()
            .border_r_1()
            .border_color(colors.line)
            .children(missed.as_ref().map(|missed| Self::campaign(missed, cx)))
            .child(
                div()
                    .flex_none()
                    .pt(px(if missed.is_some() { 10.0 } else { 12.0 }))
                    .pb(px(if self.narrow { 10.0 } else { 8.0 }))
                    .pl(px(20.0))
                    .pr(px(12.0))
                    .when(self.narrow, |this| {
                        this.border_b_1().border_color(colors.line)
                    })
                    .child(self.find.clone()),
            )
            .children(match &missed {
                Some(missed) => Some(Self::send_again(missed, cx)),
                None => (!self.narrow).then(|| self.tabs(cx)),
            })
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
