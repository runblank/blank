//! Sending a flow in a chat: the published ones.

mod draw;
mod reading;

use blank_protocol::whatsapp::{FlowLine, Part, WhatsAppNews};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, ScrollHandle, Subscription, Task, Window,
    prelude::*,
};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::{FindEvent, FindField, FindKey, Pages, PagesEvent},
};

/// The fields. They need a window, so they are made when the dialog is first drawn.
struct Fields {
    find: Entity<FindField>,
    _heard: Subscription,
}

/// The window that chooses a flow for one chat.
pub struct SendFlow {
    frame: Frame,
    focus: FocusHandle,
    list_focus: FocusHandle,
    fields: Option<Fields>,
    pages: Entity<Pages>,
    rows: Vec<FlowLine>,
    /// How many are published, and how many of them the search leaves. Missing until they are
    /// read.
    published: Option<u64>,
    total: Option<u64>,
    chosen: Option<String>,
    /// The next page was reached with the keys: whether its first row is chosen, or its last.
    toward: Option<bool>,
    /// The page that is being read is shown from its top.
    from_top: bool,
    scroll: ScrollHandle,
    list_read: Option<Task<()>>,
}

impl SendFlow {
    pub fn new(_chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let pages = cx.new(|_| Pages::narrow());
        cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read_page(cx))
            .detach();
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            fields: None,
            pages,
            rows: Vec::new(),
            published: None,
            total: None,
            chosen: None,
            toward: None,
            from_top: false,
            scroll: ScrollHandle::new(),
            list_read: None,
        };
        this.read_page(cx);
        this
    }

    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| FindField::new("Search flows", window, cx).width(292.0));
        let heard = cx.subscribe(&find, |this, _, event, cx| match event {
            FindEvent::Changed => this.search(cx),
            FindEvent::Key(key) => this.key(*key, cx),
        });
        if self.focus.is_focused(window) {
            let focus = find.focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.fields = Some(Fields {
            find,
            _heard: heard,
        });
    }

    /// Chooses the flow of this name.
    fn choose(&mut self, name: String, cx: &mut Context<Self>) {
        if self.chosen.as_ref() != Some(&name) {
            self.chosen = Some(name);
            cx.notify();
        }
    }

    /// Takes a key pressed in the search field or in the list.
    fn key(&mut self, key: FindKey, cx: &mut Context<Self>) {
        let down = match key {
            FindKey::Enter => return,
            FindKey::Down => true,
            FindKey::Up => false,
        };
        let chosen = self.chosen.as_ref();
        let here = self.rows.iter().position(|line| Some(&line.name) == chosen);
        let next = match here {
            Some(at) if down => Some(at + 1),
            Some(at) => at.checked_sub(1),
            None => Some(0),
        };
        if let Some((at, line)) = next.and_then(|at| Some((at, self.rows.get(at)?))) {
            let name = line.name.clone();
            self.scroll.scroll_to_item(at);
            return self.choose(name, cx);
        }
        let before = self.pages.read(cx).offset();
        self.pages.update(cx, |pages, cx| pages.turn(down, cx));
        if self.pages.read(cx).offset() != before {
            self.toward = Some(down);
        }
    }
}

impl PlaceView for SendFlow {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let fields = self.fields.as_ref();
        let find = fields.map(|fields| fields.find.focus_handle(cx));
        Some(find.unwrap_or_else(|| self.focus.clone()))
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Flows) {
            self.read(cx);
        }
    }
}
