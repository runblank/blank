//! The Calls tab: every call, with search and filters.

pub mod call_settings;
mod list;
pub mod phone_system;
mod reading;
mod rows;

use gpui::{Context, Entity, IntoElement, Render, Window, prelude::*};

use crate::whatsapp::{Frame, PlaceView};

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

impl PlaceView for CallsView {}

impl Render for CallsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.list(window, cx)
    }
}
