//! Ready questions, commands and what else a new chat with a number has.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// What new chats with one number begin with.
pub struct NewChats;

impl NewChats {
    pub fn new(_number: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for NewChats {}

impl Render for NewChats {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
