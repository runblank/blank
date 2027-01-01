//! The Catalog tab: every product as Meta has it.

pub mod business;
pub mod picture;
pub mod product;
pub mod rows;
pub mod setup;
pub mod show;

use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView};

/// All products.
pub struct CatalogView {
    frame: Frame,
}

impl CatalogView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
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
}

impl Render for CatalogView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
