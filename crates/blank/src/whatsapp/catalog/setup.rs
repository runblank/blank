//! Where the products come from and where orders go.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The form of the catalog.
pub struct CatalogSetup;

impl CatalogSetup {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for CatalogSetup {}

impl Render for CatalogSetup {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
