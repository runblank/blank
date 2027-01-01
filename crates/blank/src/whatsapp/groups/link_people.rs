//! Everybody who can get the link of a group, to pick some of them.

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{LinkPeopleOf, LinkPerson, ListOf, Listed},
};
use blank_theme::ActiveTheme;
use blank_whatsapp::refusals::groups::link_in_review;
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement,
    Render, ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame,
    parts::{
        FindEvent, FindField, Notice, NoticeSign, Pages, PagesEvent, Tick, When, amount::count,
        ask, found, list_count, tick_box, written_phone,
    },
};

/// Others are picked now.
pub struct PickedOthers;

/// The list of people with its pages.
pub struct LinkPeople {
    frame: Frame,
    /// The group's id.
    group: String,
    pub find: Entity<FindField>,
    pages: Entity<Pages>,
    /// The people of the page shown. Missing until they are read.
    shown: Option<Listed<LinkPerson>>,
    /// The first of all, whatever is searched for.
    first: Option<LinkPerson>,
    /// Who was picked, on whatever page they are.
    picked: Vec<LinkPerson>,
    /// The number of the business, while the link only goes to who wrote to it lately.
    in_review: Option<String>,
    scroll: ScrollHandle,
    reading: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl EventEmitter<PickedOthers> for LinkPeople {}

impl LinkPeople {
    pub fn new(group: String, frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new("Search name or number", window, cx).width(292.0));
        let pages = cx.new(|_| Pages::narrow());
        let heard = [
            cx.subscribe(&find, |this, _, event, cx| {
                if *event == FindEvent::Changed {
                    this.pages.update(cx, |pages, cx| pages.restart(cx));
                    this.turned(cx);
                }
            }),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.turned(cx)),
        ];
        let mut this = Self {
            frame,
            group,
            find,
            pages,
            shown: None,
            first: None,
            picked: Vec::new(),
            in_review: None,
            scroll: ScrollHandle::new(),
            reading: None,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    /// Lets only those be picked who wrote lately to the number named here, or everybody.
    pub fn set_in_review(&mut self, number: Option<String>, cx: &mut Context<Self>) {
        if self.in_review != number {
            self.in_review = number;
            cx.notify();
        }
    }

    pub fn picked(&self) -> &[LinkPerson] {
        &self.picked
    }

    /// Whose phone shows the link: the first who is picked, or else the first of all.
    pub fn on_phone(&self) -> Option<&LinkPerson> {
        let shown = self.shown.iter().flat_map(|shown| &shown.rows);
        let mut picked = shown.filter(|person| self.is_picked(person));
        picked
            .next()
            .or(self.picked.first())
            .or(self.first.as_ref())
    }

    fn is_picked(&self, person: &LinkPerson) -> bool {
        self.picked.iter().any(|one| one.phone == person.phone)
    }

    /// Shows another part of the list from its top.
    fn turned(&mut self, cx: &mut Context<Self>) {
        self.scroll.set_offset(gpui::Point::default());
        self.read(cx);
    }

    /// Reads the people of the page that shows.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        let words = self.find.read(cx).words(cx);
        let search = (!words.is_empty()).then(|| words.to_string());
        let pages = self.pages.read(cx);
        let first = search.is_none() && pages.offset() == 0;
        let list = ListOf {
            from: pages.offset(),
            count: pages.limit(),
            find: ListQuery {
                search,
                ..ListQuery::default()
            },
        };
        let asked = LinkPeopleOf {
            group: self.group.clone(),
            list,
        };
        let frame = self.frame.clone();
        let came = move |this: &mut Self, found: Listed<LinkPerson>, cx: &mut Context<Self>| {
            let total = found.total;
            let gone = this
                .pages
                .update(cx, |pages, cx| pages.set_total(total, cx));
            if first {
                this.first = found.rows.first().cloned();
            }
            this.shown = Some(found);
            if gone {
                this.read(cx);
            }
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppLinkPeople, _>(&frame, asked, cx, came);
    }

    fn press(&mut self, person: &LinkPerson, cx: &mut Context<Self>) {
        match self.is_picked(person) {
            true => self.picked.retain(|one| one.phone != person.phone),
            false => self.picked.push(person.clone()),
        }
        cx.emit(PickedOthers);
        cx.notify();
    }

    /// How many there are, as long as the line with the pages doesn't say it.
    pub fn many(&self, cx: &App) -> Option<Div> {
        let shown = self.shown.as_ref()?;
        if self.pages.read(cx).is_shown() {
            return None;
        }
        let words = match self.find.read(cx).words(cx).is_empty() {
            true => format!("{} people", count(shown.total)),
            false => format!("{} of {}", count(shown.total), count(shown.all)),
        };
        Some(list_count(words, cx))
    }

    fn row(
        &self,
        person: &LinkPerson,
        search: &str,
        wrote_width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let picked = self.is_picked(person);
        let off = self.in_review.is_some() && person.wrote_at.is_none();
        let tick = if picked { Tick::Ticked } else { Tick::Empty };
        let row = div()
            .id(SharedString::from(person.phone.clone()))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.0))
            .h(px(36.0))
            .px(px(20.0))
            .border_b_1()
            .border_color(colors.line)
            .child(tick_box(tick, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(found(written_phone(&person.person), search, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(140.0))
                    .text_color(colors.soft)
                    .child(found(written_phone(&person.phone), search, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(wrote_width))
                    .whitespace_nowrap()
                    .text_color(colors.soft)
                    .children(wrote(person)),
            );
        if off {
            return row.opacity(0.45);
        }
        let person = person.clone();
        row.cursor_pointer()
            .hover(move |row| row.bg(colors.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.press(&person, cx)))
    }
}

/// The day somebody wrote who can still be answered. A call keeps that open too, so it may be
/// some days ago.
fn wrote(person: &LinkPerson) -> Option<String> {
    let at = When::at(person.wrote_at?);
    let day = at.day_line(When::now());
    Some(match day.as_str() {
        "Today" | "Yesterday" => format!("Wrote {}", day.to_lowercase()),
        _ => format!("Wrote {}", at.date()),
    })
}

impl Focusable for LinkPeople {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}

impl Render for LinkPeople {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notice = self.in_review.as_ref().map(|number| {
            let notice = Notice::new(link_in_review(number).why).sign(NoticeSign::Clock);
            div().flex_none().mx(px(20.0)).my(px(12.0)).child(notice)
        });
        let search = self.find.read(cx).words(cx).to_string();
        let people = self.shown.iter().flat_map(|shown| shown.rows.clone());
        let people: Vec<LinkPerson> = people.collect();
        let dated = |person| wrote(person).is_some_and(|words| words.ends_with(char::is_numeric));
        let width = if people.iter().any(dated) {
            124.0
        } else {
            92.0
        };
        let rows = people
            .iter()
            .map(|person| self.row(person, &search, width, cx));
        let rows: Vec<_> = rows.collect();
        let none = (self.shown.is_some() && rows.is_empty()).then(|| {
            div()
                .p(px(26.0))
                .text_color(cx.theme().colors.soft)
                .child("Nothing found.")
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(notice)
            .child(
                div()
                    .id("link-people")
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .children(none),
            )
            .child(self.pages.clone())
    }
}
