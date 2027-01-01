//! The people a number has blocked.

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{BlockedOf, BlockedPerson, Listed, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::{ChangePerson, PersonAction};
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::doing::run;
use crate::list_choices::grouped;
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{
        ColumnWidth, FindEvent, FindField, Pages, PagesEvent, Table, TableColumn, When, found,
        list_asked, list_bar, list_count, written_phone,
    },
};

/// How many people a number can block.
const MOST_BLOCKED: u64 = 64_000;

/// All blocked people of one number.
pub struct BlockedView {
    frame: Frame,
    number: String,
    /// The people on the page shown.
    people: Vec<BlockedPerson>,
    /// How many there are without a search, once the server has said.
    all: Option<u64>,
    /// The ask that is under way. Another one takes its place.
    reading: Option<Task<()>>,
    /// The chat of somebody who could not be unblocked, and why.
    refused: Option<(String, String)>,
    list: Option<List>,
}

/// The parts of the list, made when the window first draws it.
struct List {
    find: Entity<FindField>,
    table: Entity<Table>,
    pages: Entity<Pages>,
    _heard: [Subscription; 2],
}

impl BlockedView {
    pub fn new(number: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            number,
            people: Vec::new(),
            all: None,
            reading: None,
            refused: None,
            list: None,
        }
    }

    fn make_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| FindField::new("Search", window, cx).width(252.0));
        let pages = cx.new(|cx| Pages::new(window, cx));
        let columns = vec![
            TableColumn::new("person", "Name or number", ColumnWidth::Share(1.0)).without_order(),
            TableColumn::new("at", "Blocked on", ColumnWidth::Fixed(260.0)).without_order(),
            TableColumn::new("unblock", "", ColumnWidth::Fixed(100.0)).without_order(),
        ];
        let this = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |at: usize, _: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.cells(at, cx))
                    .unwrap_or_default()
            };
            Table::new(columns, cells, cx).still()
        });
        let heard = [
            cx.subscribe(&find, |this, _, event, cx| {
                if *event == FindEvent::Changed {
                    if let Some(list) = &this.list {
                        list.pages.update(cx, |pages, cx| pages.restart(cx));
                    }
                    this.read(true, cx);
                }
            }),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read(true, cx)),
        ];
        self.list = Some(List {
            find,
            table,
            pages,
            _heard: heard,
        });
        self.read(true, cx);
    }

    /// Reads the page that is shown. `from_top` shows its first row.
    fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        let Some(list) = &self.list else {
            return;
        };
        let words = list.find.read(cx).words(cx);
        let query = ListQuery {
            search: (!words.is_empty()).then(|| words.to_string()),
            ..ListQuery::default()
        };
        let asked = BlockedOf {
            number: self.number.clone(),
            list: list_asked(query, None, &list.pages, cx),
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppBlocked>(asked, cx))
        else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            if let Ok(told) = asked.await {
                this.update(cx, |this, cx| this.take(told, from_top, cx))
                    .ok();
            }
        }));
    }

    fn take(&mut self, told: Listed<BlockedPerson>, from_top: bool, cx: &mut Context<Self>) {
        let Some(list) = &self.list else {
            return;
        };
        let gone = list
            .pages
            .update(cx, |pages, cx| pages.set_total(told.total, cx));
        if gone {
            self.read(true, cx);
            return;
        }
        let nobody = told.all == 0;
        list.table.update(cx, |table, cx| {
            table.say_when_empty(if nobody {
                "Nobody is blocked."
            } else {
                "Nothing found."
            });
            table.set_rows(told.rows.len(), None, from_top, cx);
        });
        self.people = told.rows;
        self.all = Some(told.all);
        cx.notify();
    }

    fn unblock(&mut self, chat: String, cx: &mut Context<Self>) {
        let with = ChangePerson {
            chat: chat.clone(),
            action: PersonAction::Unblock,
        };
        run::<ChangePerson, _>(&self.frame, &with, cx, |this, refusals, cx| {
            let first = refusals.into_iter().next();
            this.refused = first.map(|refusal| (chat, refusal.why));
            this.read(false, cx);
            cx.notify();
        });
    }

    /// What stands in one row.
    fn cells(&self, at: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (Some(person), Some(list)) = (self.people.get(at), &self.list) else {
            return Vec::new();
        };
        let name = match &person.phone {
            Some(phone) if person.person.is_empty() => written_phone(phone),
            _ => person.person.clone(),
        };
        let words = list.find.read(cx).words(cx);
        let chat = person.chat.clone();
        let refused = self.refused.as_ref().filter(|(of, _)| *of == chat);
        let colors = cx.theme().colors;
        let why =
            refused.map(|(_, why)| div().truncate().text_color(colors.bad).child(why.clone()));
        let unblock = Button::new(("unblock", at), "Unblock")
            .plain()
            .low(24.0)
            .on_click(cx.listener(move |this, _, _, cx| this.unblock(chat.clone(), cx)));
        vec![
            div()
                .flex()
                .gap(px(10.0))
                .child(div().text_strong().child(found(name, words, cx)))
                .children(why)
                .into_any_element(),
            div()
                .text_color(colors.soft)
                .child(When::at(person.at).full_date_and_time())
                .into_any_element(),
            div().flex().justify_end().child(unblock).into_any_element(),
        ]
    }
}

impl PlaceView for BlockedView {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) || news.parts.contains(&Part::Chats) {
            self.read(false, cx);
        }
    }
}

impl Render for BlockedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.list.is_none() {
            self.make_list(window, cx);
        }
        let page = div().flex().flex_col().flex_1().min_h_0();
        let Some(list) = &self.list else {
            return page;
        };
        let count = self.all.map(|all| {
            let words = format!("{} of {}", grouped(all), grouped(MOST_BLOCKED));
            list_count(words, cx)
        });
        let bar = list_bar()
            .h(px(44.0))
            .pt(px(5.0))
            .pb(px(0.0))
            .child(list.find.clone())
            .children(count);
        page.child(bar)
            .child(list.table.clone())
            .child(list.pages.clone())
    }
}
