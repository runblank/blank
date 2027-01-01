//! The account at Meta: what it allows, how it is paid and how each number stands.

pub mod blue_tick;
pub mod pin_and_storage;
pub mod username;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The account at Meta.
pub struct AccountView;

impl AccountView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for AccountView {}

impl Render for AccountView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
