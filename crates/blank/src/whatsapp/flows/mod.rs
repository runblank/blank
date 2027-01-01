//! The Flows tab: every form people fill in inside WhatsApp.

pub mod behind_button;
mod find_place;
pub mod flow_form;
mod list;
pub mod panel;
mod reading;
mod rows;
pub mod send_flow;

use blank_protocol::whatsapp::{Part, Problem, WhatsAppNews};
use blank_ui::icons;
use gpui::{AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Window, prelude::*};

use crate::whatsapp::{Frame, Place, PlaceView};

use list::FlowList;

/// Whether Meta lets this business publish flows.
fn can_publish(frame: &Frame, cx: &App) -> bool {
    let store = frame.store().map(|store| store.read(cx));
    let standing = store.and_then(|store| store.whatsapp());
    standing.is_none_or(|standing| !standing.problems.contains(&Problem::NotVerified))
}

/// All flows.
pub struct FlowsView {
    frame: Frame,
    /// The flow whose panel stands beside the list.
    beside: Option<String>,
    /// It needs a window, so it is made when it is first drawn.
    list: Option<Entity<FlowList>>,
}

impl FlowsView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            beside: None,
            list: None,
        }
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<FlowList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let (frame, beside) = (self.frame.clone(), self.beside.clone());
        let list = cx.new(|cx| FlowList::new(frame, beside, window, cx));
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

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = match side {
            Some(Place::Flow { flow }) => Some(flow.clone()),
            _ => None,
        };
        if let Some(list) = &self.list {
            let beside = self.beside.clone();
            list.update(cx, |list, cx| list.stand_beside(beside, cx));
        }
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
