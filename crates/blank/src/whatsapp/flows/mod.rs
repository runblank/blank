//! The Flows tab: every form people fill in inside WhatsApp.

pub mod flow_form;
mod list;
pub mod panel;
mod reading;
mod rows;
pub mod send_flow;

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use blank_ui::icons;
use gpui::{AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Window, prelude::*};

use crate::whatsapp::{Frame, Place, PlaceView};

use list::FlowList;

/// All flows.
pub struct FlowsView {
    frame: Frame,
    /// It needs a window, so it is made when it is first drawn.
    list: Option<Entity<FlowList>>,
}

impl FlowsView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame, list: None }
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<FlowList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let frame = self.frame.clone();
        let list = cx.new(|cx| FlowList::new(frame, window, cx));
        // The keys go through the rows from the start.
        window.focus(&list.focus_handle(cx), cx);
        self.list = Some(list.clone());
        list
    }
}

impl PlaceView for FlowsView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        let form = Place::FlowForm { flow: None };
        let create = self.frame.opens("create-flow", "Create flow", form);
        vec![create.icon(icons::PLUS).into_any_element()]
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Flows)
            && let Some(list) = &self.list
        {
            list.update(cx, |list, cx| list.read(false, cx));
        }
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        self.list.as_ref().map(|list| list.focus_handle(cx))
    }
}

impl Render for FlowsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.list(window, cx)
    }
}
