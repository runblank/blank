//! The messages that show something from the catalog.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, Show, parts::Dialog};

/// The window that writes one such message.
pub struct ShowDialog {
    what: Show,
    frame: Frame,
    focus: FocusHandle,
}

impl ShowDialog {
    pub fn new(_chat: String, what: Show, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            what,
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for ShowDialog {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for ShowDialog {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new(self.what.name(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
