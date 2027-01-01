//! The Catalog tab: every product as Meta has it.

pub mod business;
mod list;
pub mod picture;
pub mod product;
pub mod rows;
pub mod setup;
pub mod show;

use blank_protocol::whatsapp::WhatsAppNews;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window, div,
    prelude::*,
};

use self::list::ProductList;
use crate::whatsapp::{Frame, Place, PlaceView};

/// All products.
pub struct CatalogView {
    frame: Frame,
    /// Made when the tab is drawn first, because they belong to a window.
    list: Option<Entity<ProductList>>,
}

impl CatalogView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame, list: None }
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<ProductList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let frame = self.frame.clone();
        let list = cx.new(|cx| ProductList::new(frame, window, cx));
        // The keys go through the rows from the start.
        window.focus(&list.focus_handle(cx), cx);
        self.list = Some(list.clone());
        list
    }
}

impl PlaceView for CatalogView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.frame
                .opens("set-up-catalog", "Set up", Place::CatalogSetup)
                .plain()
                .into_any_element(),
        ]
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if let Some(list) = &self.list {
            list.update(cx, |list, cx| list.heard(news, cx));
        }
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        self.list.as_ref().map(|list| list.focus_handle(cx))
    }
}

impl Render for CatalogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(window, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(list)
    }
}
