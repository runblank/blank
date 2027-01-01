//! The Calls tab: every call, with search and filters.

pub mod call_settings;
mod list;
pub mod phone_system;
mod reading;
mod rows;

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use gpui::{App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window, prelude::*};

use crate::whatsapp::{Frame, Place, PlaceView};

use list::CallList;

/// All calls.
pub struct CallsView {
    frame: Frame,
    /// It needs a window, so it is made when it is first drawn.
    list: Option<Entity<CallList>>,
}

impl CallsView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame, list: None }
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<CallList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let frame = self.frame.clone();
        let list = cx.new(|cx| CallList::new(frame, window, cx));
        self.list = Some(list.clone());
        list
    }
}

impl PlaceView for CallsView {
    /// The tab of the title row shows every call again.
    fn go(&mut self, _place: &Place, cx: &mut Context<Self>) {
        if let Some(list) = &self.list {
            list.update(cx, |list, cx| list.show_tab(false, cx));
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Calls)
            && let Some(list) = &self.list
        {
            list.update(cx, |list, cx| list.read(false, cx));
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let list = self.list.as_ref();
        list.is_some_and(|list| list.update(cx, CallList::dismiss))
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        self.list.as_ref().map(|list| list.focus_handle(cx))
    }
}

impl Render for CallsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.list(window, cx)
    }
}
