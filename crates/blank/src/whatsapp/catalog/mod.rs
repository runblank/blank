//! The Catalog tab: every product as Meta has it.

pub mod business;
pub mod product;
pub mod setup;
pub mod show;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All products.
pub struct CatalogView;

impl CatalogView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for CatalogView {}

impl Render for CatalogView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
