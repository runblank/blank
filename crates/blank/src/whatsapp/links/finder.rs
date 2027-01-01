//! The search field and the filters over a list of the Links tab.

use blank_core::ListQuery;
use blank_protocol::{call, whatsapp::ListName};
use gpui::{
    App, Context, Entity, EventEmitter, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame,
    parts::{
        Filter, FilterEvent, FilterRow, FindEvent, FindField, ask, query_asked, values_asked,
        values_offered,
    },
};

/// The width of the search field, alone and beside a side panel, where it leaves the filters
/// room on its line.
const FIND_WIDTH: f32 = 252.0;
const FIND_WIDTH_BESIDE: f32 = 160.0;

/// What a list can be searched and filtered by.
pub struct Finding {
    pub list: ListName,
    /// What the empty search field says.
    pub hint: &'static str,
    pub filters: Vec<Filter>,
    /// The words for a value of a filter.
    pub value: fn(&str) -> SharedString,
    /// How many the list has, in words.
    pub count: fn(u64) -> String,
}

/// Other words are searched, or the filters leave something else.
pub struct FindingChanged;

/// The search field and the filters.
pub struct Finder {
    frame: Frame,
    what: Finding,
    find: Entity<FindField>,
    filters: Entity<FilterRow>,
    reading: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl EventEmitter<FindingChanged> for Finder {}

impl Finder {
    pub fn new(what: Finding, frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| FindField::new(what.hint, window, cx).width(FIND_WIDTH));
        let filters = what.filters.clone();
        let filters = cx.new(|cx| FilterRow::new(filters, cx).wraps());
        let heard = [
            cx.subscribe(&find, |_, _, event, cx| {
                if matches!(event, FindEvent::Changed) {
                    cx.emit(FindingChanged);
                }
            }),
            cx.subscribe(&filters, |this, _, event, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key.clone(), cx),
                FilterEvent::Changed => cx.emit(FindingChanged),
            }),
        ];
        Self {
            frame,
            what,
            find,
            filters,
            reading: None,
            _heard: heard,
        }
    }

    /// What is searched and filtered now.
    pub fn query(&self, cx: &App) -> ListQuery {
        query_asked(&self.find, &self.filters, None, cx)
    }

    /// The words that are searched.
    pub fn words<'a>(&self, cx: &'a App) -> &'a str {
        self.find.read(cx).words(cx)
    }

    /// How many the list has, and how many of them the search and the filters leave.
    pub fn count(&self, total: u64, all: u64) -> String {
        match total == all {
            true => (self.what.count)(all),
            false => format!("{total} of {all}"),
        }
    }

    /// Leaves room for a side panel while one is open.
    pub fn fit(&self, narrow: bool, cx: &mut Context<Self>) {
        let width = if narrow {
            FIND_WIDTH_BESIDE
        } else {
            FIND_WIDTH
        };
        self.find.update(cx, |find, cx| find.set_width(width, cx));
    }

    /// Leaves nothing out any more.
    pub fn clear(&self, cx: &mut Context<Self>) {
        self.find.update(cx, |find, cx| find.set_words("", cx));
        self.filters.update(cx, |filters, cx| {
            if !filters.is_empty() {
                filters.clear(cx);
            }
        });
    }

    /// Reads the values the filter `key` offers.
    fn read_values(&mut self, key: SharedString, cx: &mut Context<Self>) {
        let query = query_asked(&self.find, &self.filters, Some(&key), cx);
        let asked = values_asked(self.what.list, &key, query);
        let came = move |this: &mut Self, values, cx: &mut Context<Self>| {
            let values = values_offered(values, this.what.value);
            let filters = &this.filters;
            filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
        };
        self.reading = ask::<call::WhatsAppValues, _>(&self.frame, asked, cx, came);
    }
}

impl Render for Finder {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_start()
            .gap(px(8.0))
            .child(self.find.clone())
            .child(self.filters.clone())
    }
}
