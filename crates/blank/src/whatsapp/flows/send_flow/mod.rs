//! Sending a flow in a chat: the published ones.

mod draw;
mod reading;

use blank_protocol::whatsapp::{FlowLine, Part, WhatsAppNews};
use gpui::{App, Context, Entity, FocusHandle, ScrollHandle, Task, prelude::*};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::{Pages, PagesEvent},
};

/// The window that chooses a flow for one chat.
pub struct SendFlow {
    frame: Frame,
    focus: FocusHandle,
    pages: Entity<Pages>,
    rows: Vec<FlowLine>,
    /// How many there are. Missing until they are read.
    total: Option<u64>,
    chosen: Option<String>,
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
            pages,
            rows: Vec::new(),
            total: None,
            chosen: None,
            from_top: false,
            scroll: ScrollHandle::new(),
            list_read: None,
        };
        this.read_page(cx);
        this
    }

    /// Chooses the flow of this name.
    fn choose(&mut self, name: String, cx: &mut Context<Self>) {
        if self.chosen.as_ref() != Some(&name) {
            self.chosen = Some(name);
            cx.notify();
        }
    }
}

impl PlaceView for SendFlow {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Flows) {
            self.read(cx);
        }
    }
}
