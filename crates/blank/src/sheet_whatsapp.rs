//! The WhatsApp chats with the person a record is about.

use gpui::{Context, Empty, Entity, IntoElement, Render, Window};

use crate::store::Store;

/// The chats with one phone number on a record's sheet, the newest first.
pub struct SheetWhatsApp;

impl SheetWhatsApp {
    pub fn new(_phone: String, _store: Entity<Store>, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for SheetWhatsApp {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
