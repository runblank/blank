//! The row above the bar while a call rings or goes on, over every screen of Blank.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::Frame;

/// The call of this window.
pub struct CallBar;

impl CallBar {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }

    /// Whether a call rings or goes on, so that the row shows.
    pub fn shows(&self) -> bool {
        false
    }
}

impl Render for CallBar {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
