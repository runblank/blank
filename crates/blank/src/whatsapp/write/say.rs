//! The messages with more than words in them, each in a window with the phone beside it.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, Say, parts::Dialog};

/// The window that writes one such message.
pub struct SayDialog {
    what: Say,
    frame: Frame,
    focus: FocusHandle,
}

impl SayDialog {
    pub fn new(_chat: String, what: Say, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            what,
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for SayDialog {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for SayDialog {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new(self.what.name(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
