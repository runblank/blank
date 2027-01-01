//! Making and changing a link.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The form of a link.
pub struct LinkForm;

impl LinkForm {
    pub fn new(_link: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for LinkForm {}

impl Render for LinkForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
