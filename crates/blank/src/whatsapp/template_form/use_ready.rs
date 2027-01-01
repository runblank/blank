//! Making a template from a ready one.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The short form that makes a ready template the owner's own.
pub struct UseReady;

impl UseReady {
    pub fn new(_name: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for UseReady {}

impl Render for UseReady {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
