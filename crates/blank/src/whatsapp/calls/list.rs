//! The list of calls: what it holds, and what a click does in it.

use blank_protocol::whatsapp::{Call, Listed};
use blank_ui::{PickChoice, Segmented, SegmentedEvent};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::rows::{TIME, columns};
use crate::whatsapp::{
    Frame, Place,
    call::button,
    parts::{
        Filter, FilterEvent, FilterRow, FindEvent, FindField, Pages, PagesEvent, Table, TableEvent,
        TableOrder, amount::count, filter_bar, list_count,
    },
};

/// The names of the two tabs: every call, and the ones nobody took.
const ALL: &str = "All";
const MISSED: &str = "Missed";

/// How wide the search field is.
const FIND_WIDTH: f32 = 252.0;

/// The room the line over the list needs without how many there are.
const LINE: f32 = 700.0;

/// The list with its search field, tabs, filters and pages.
pub(super) struct CallList {
    pub(super) frame: Frame,
    /// It shows only the calls that nobody took.
    pub(super) missed: bool,
    pub(super) find: Entity<FindField>,
    tabs: Entity<Segmented>,
    pub(super) filters: Entity<FilterRow>,
    pub(super) pages: Entity<Pages>,
    pub(super) table: Entity<Table>,
    /// The calls of the page shown.
    pub(super) rows: Vec<Call>,
    /// How many the search and the filters leave. Missing until the first page was read.
    total: Option<u64>,
    /// The page that is being read is shown from its top.
    pub(super) from_top: bool,
    pub(super) reading: Option<Task<()>>,
    pub(super) values_read: Option<Task<()>>,
    /// How many calls wait for somebody to call back, as the tab says.
    counted: Option<u64>,
    /// The call whose caller can't be called back now, and why.
    pub(super) kept: Option<(String, String)>,
    _heard: Vec<Subscription>,
}

/// The filters over a tab. Nobody took a missed call, so there is less to narrow it by.
fn filters_offered(missed: bool) -> Vec<Filter> {
    let (number, date) = (
        Filter::values("number", "Number"),
        Filter::days(TIME, "Date"),
    );
    if missed {
        return vec![number, date];
    }
    vec![
        Filter::values("kind", "Call"),
        number,
        Filter::values("taken_by", "Taken by"),
        date,
    ]
}

impl CallList {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| {
            let find = FindField::new("Search name or number", window, cx);
            find.width(FIND_WIDTH).gives_way()
        });
        let tabs = cx.new(|cx| {
            let choices = [ALL, MISSED].map(|name| PickChoice::new(name, name));
            Segmented::new(cx)
                .like_field()
                .with_choices(choices.to_vec())
                .with_chosen(ALL)
        });
        let filters = cx.new(|cx| FilterRow::new(filters_offered(false), cx).wraps());
        let pages = cx.new(|cx| Pages::new(window, cx));
        let list = cx.weak_entity();
        let table = cx.new(|cx| {
            let cells = move |row: usize, _: &mut Window, cx: &mut App| {
                let shown = list.upgrade();
                shown
                    .map(|shown| shown.read(cx).cells(row, &list, cx))
                    .unwrap_or_default()
            };
            // A click on a row opens its chat, so the keys don't go through the rows.
            Table::new(columns(), cells, cx)
                .ordered_by(TIME, true)
                .keys_reach(|_, _| false)
        });
        let mut heard = vec![
            cx.subscribe(&find, |this, _, event, cx| {
                if *event == FindEvent::Changed {
                    this.search(cx);
                }
            }),
            cx.subscribe(&tabs, |this, _, event, cx| {
                let SegmentedEvent::Picked(name) = event;
                this.show_tab(name.as_ref() == MISSED, cx);
            }),
            cx.subscribe(&filters, |this, _, event, cx| match event {
                FilterEvent::Opened(key) => this.read_values(key, cx),
                FilterEvent::Changed => this.search(cx),
            }),
            cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read(true, cx)),
            cx.subscribe(&table, |this, _, event, cx| match event {
                TableEvent::Ordered(_) => this.search(cx),
                TableEvent::Picked(row) => this.open_row(*row, cx),
                _ => {}
            }),
        ];
        let store = frame.store();
        heard.extend(store.map(|store| cx.observe(store, |this, _, cx| this.count_missed(cx))));
        let mut this = Self {
            frame,
            missed: false,
            find,
            tabs,
            filters,
            pages,
            table,
            rows: Vec::new(),
            total: None,
            from_top: false,
            reading: None,
            values_read: None,
            counted: None,
            kept: None,
            _heard: heard,
        };
        this.count_missed(cx);
        this.read(true, cx);
        this
    }

    /// Shows every call or only the missed ones, with nothing searched or filtered.
    pub(super) fn show_tab(&mut self, missed: bool, cx: &mut Context<Self>) {
        self.missed = missed;
        let name = if missed { MISSED } else { ALL };
        self.tabs
            .update(cx, |tabs, cx| tabs.set_chosen(Some(name.into()), cx));
        self.find.update(cx, |find, cx| find.set_words("", cx));
        self.filters.update(cx, |filters, cx| {
            // Nothing stays picked for a filter that was gone.
            filters.set_filters(Vec::new(), cx);
            filters.set_filters(filters_offered(missed), cx);
        });
        let newest = TableOrder {
            key: TIME.into(),
            falls: true,
        };
        self.table
            .update(cx, |table, cx| table.set_order(newest, cx));
        self.search(cx);
    }

    /// Opens the chat that a call belongs to.
    pub(super) fn open_row(&mut self, row: usize, cx: &mut Context<Self>) {
        // Nothing stays marked for when somebody comes back.
        self.table.update(cx, |table, cx| table.mark(None, cx));
        if let Some(call) = self.rows.get(row) {
            let chat = Some(call.chat.clone());
            self.frame.open(Place::Chats { chat }, cx);
        }
    }

    /// Calls somebody back. What keeps a person from it shows under the button.
    pub(super) fn call_back(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(call) = self.rows.get(row) else {
            return;
        };
        let (list, about) = (cx.weak_entity(), call.id.clone());
        let told = move |why: String, cx: &mut App| {
            let shown = list.update(cx, |list, cx| {
                list.kept = Some((about, why));
                cx.notify();
            });
            shown.ok();
        };
        button::call_back(&self.frame, call.chat.clone(), told, cx);
    }

    /// Closes the small window under a button. Returns whether it was open.
    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.kept.take().is_some()
    }

    /// Writes beside "Missed" how many wait for somebody to call back.
    fn count_missed(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let missed = store.read(cx).whatsapp_counts().missed;
        if self.counted == Some(missed) {
            return;
        }
        self.counted = Some(missed);
        let words = (missed > 0).then(|| count(missed).into());
        self.tabs
            .update(cx, |tabs, cx| tabs.set_count(MISSED, words, cx));
    }

    /// Takes the page that was read.
    pub(super) fn came(&mut self, page: Listed<Call>, cx: &mut Context<Self>) {
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(page.total, cx)) {
            return self.read(true, cx);
        }
        self.rows = page.rows;
        self.total = Some(page.total);
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        let empty = match page.all {
            0 => "No calls yet.",
            _ => "Nothing found.",
        };
        self.table.update(cx, |table, cx| {
            table.say_when_empty(empty);
            table.set_rows(rows, None, from_top, cx);
        });
        cx.notify();
    }

    /// The line over the list: the search field, the tabs, the filters and how many there are.
    fn bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        // The line with the pages says it too.
        let shown = self.pages.read(cx).is_shown();
        let words = self.total.filter(|_| !shown).map(|total| match total {
            1 => "1 call".to_string(),
            total => format!("{} calls", count(total)),
        });
        let first = vec![
            self.find.clone().into_any_element(),
            self.tabs.clone().into_any_element(),
        ];
        let words = words.map(|words| list_count(words, cx));
        let room = self.table.read(cx).width(window);
        filter_bar(first, &self.filters, words, room, LINE)
    }
}

impl Focusable for CallList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.table.focus_handle(cx)
    }
}

impl Render for CallList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h(px(0.0))
            .child(self.bar(window, cx))
            .child(self.table.clone())
            .child(self.pages.clone())
    }
}
