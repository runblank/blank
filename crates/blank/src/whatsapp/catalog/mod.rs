//! The Catalog tab: every product as Meta has it.

mod bar;
pub mod business;
pub mod business_fields;
pub mod choice;
pub mod chosen;
mod copy_link;
mod list;
pub mod picker;
pub mod picture;
pub mod product;
pub mod read_products;
pub mod rows;
pub mod sections;
pub mod setup;
pub mod setup_fields;
pub mod value;

use blank_protocol::whatsapp::WhatsAppNews;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Window, div,
    prelude::*,
};

use self::{copy_link::CopyLink, list::ProductList};
use crate::whatsapp::{Frame, Place, PlaceView};

/// All products.
pub struct CatalogView {
    frame: Frame,
    /// Made when the tab is drawn first, because they belong to a window.
    list: Option<Entity<ProductList>>,
    link: Option<Entity<CopyLink>>,
    /// The code of the product whose panel is open.
    beside: Option<String>,
}

impl CatalogView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            list: None,
            link: None,
            beside: None,
        }
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<ProductList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let (frame, beside) = (self.frame.clone(), self.beside.clone());
        let list = cx.new(|cx| {
            let mut list = ProductList::new(frame, window, cx);
            list.set_beside(beside, cx);
            list
        });
        // The keys go through the rows from the start.
        window.focus(&list.focus_handle(cx), cx);
        self.list = Some(list.clone());
        list
    }
}

impl PlaceView for CatalogView {
    fn buttons(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let frame = self.frame.clone();
        let link = self
            .link
            .get_or_insert_with(|| cx.new(|cx| CopyLink::new(frame, window, cx)));
        vec![
            link.clone().into_any_element(),
            self.frame
                .opens("set-up-catalog", "Set up", Place::CatalogSetup)
                .plain()
                .into_any_element(),
        ]
    }

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = match side {
            Some(Place::Product { code }) => Some(code.clone()),
            _ => None,
        };
        if let Some(list) = &self.list {
            let beside = self.beside.clone();
            list.update(cx, |list, cx| list.set_beside(beside, cx));
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if let Some(list) = &self.list {
            list.update(cx, |list, cx| list.heard(news, cx));
        }
        if let Some(link) = &self.link {
            link.update(cx, |link, cx| link.heard(news, cx));
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let link = self.link.as_ref();
        link.is_some_and(|link| link.update(cx, |link, cx| link.close(cx)))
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
