//! The page of the actions that run at a time of their own: what runs, what waits for its
//! time and what is done, with one of them opened beside them.

pub mod change_time;
pub mod opened;
pub mod parts;

use blank_protocol::{ScheduledOf, ScheduledPart, ScheduledRows};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    App, Context, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*, px,
};

use crate::store::{Store, StoreEvent};
use parts::{PAGE, PARTS, Parts};

/// The page of the actions that run at a time of their own.
pub struct ScheduledView {
    store: Option<Entity<Store>>,
    _news: Option<Subscription>,
    /// The rows, and whether they were read.
    parts: Parts,
    found: bool,
    /// Whether something changed since the rows were read.
    stale: bool,
    reading: Option<Task<()>>,
}

impl ScheduledView {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self {
            store: None,
            _news: None,
            parts: Parts::default(),
            found: false,
            stale: true,
            reading: None,
        }
    }

    /// The store the page reads through.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        self._news = Some(cx.subscribe(&store, |this, _, event, cx| {
            if matches!(event, StoreEvent::Changed | StoreEvent::Scheduled) {
                this.read_again(cx);
            }
        }));
        self.store = Some(store);
        self.read_again(cx);
    }

    /// Forgets what was read, as when the window goes to another workspace.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.parts = Parts::default();
        self.found = false;
        self.stale = true;
        self.reading = None;
        cx.notify();
    }

    /// Reads what is shown again as soon as the page is drawn.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.stale = true;
        cx.notify();
    }

    /// Reads the first rows of every part.
    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let store = store.read(cx);
        let firsts = PARTS.map(|part| ask(store, part, cx));
        let [Some(running), Some(scheduled), Some(completed)] = firsts else {
            return;
        };
        self.stale = false;
        self.reading = Some(cx.spawn(async move |this, cx| {
            let firsts = (running.await, scheduled.await, completed.await);
            if let (Ok(running), Ok(scheduled), Ok(completed)) = firsts {
                let firsts = [running, scheduled, completed];
                this.update(cx, |this, cx| this.take_firsts(firsts, cx))
                    .ok();
            }
            this.update(cx, |this, cx| {
                this.reading = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Takes the first rows of every part.
    fn take_firsts(&mut self, firsts: [ScheduledRows; 3], cx: &mut Context<Self>) {
        self.found = true;
        for (part, rows) in PARTS.into_iter().zip(firsts) {
            self.parts.part_mut(part).take_first(rows);
        }
        cx.notify();
    }
}

/// Asks for the first rows of `part`.
fn ask(
    store: &Store,
    part: ScheduledPart,
    cx: &App,
) -> Option<Task<anyhow::Result<ScheduledRows>>> {
    let asked = ScheduledOf {
        part,
        find: String::new(),
        after: None,
        limit: PAGE,
    };
    store.scheduled_rows(asked, cx)
}

impl Render for ScheduledView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stale && self.reading.is_none() {
            self.read(cx);
        }
        let page = div().relative().flex().flex_1().min_h_0().size_full();
        if !self.found {
            return page;
        }
        if self.parts.is_empty() {
            return page.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .px(px(40.0))
                    .text_center()
                    .text_body()
                    .text_color(cx.theme().colors.soft)
                    .child(
                        "Nothing is scheduled. Ask for something below and say when it should \
                         happen.",
                    ),
            );
        }
        page
    }
}
