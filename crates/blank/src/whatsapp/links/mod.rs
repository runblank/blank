//! The Links tab: links with their codes, ad greetings and sign-up links.

pub mod greeting;
pub mod greeting_form;
pub mod link;
pub mod link_form;
pub mod new_chats;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, LinksPart, PlaceView};

/// All links, ad greetings or sign-up links.
pub struct LinksView;

impl LinksView {
    pub fn new(_part: LinksPart, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for LinksView {}

impl Render for LinksView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
