//! Asking somebody whether they may be called.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::Dialog};

/// The window that asks to call one person.
pub struct AskToCall {
    frame: Frame,
    focus: FocusHandle,
}

impl AskToCall {
    pub fn new(_chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for AskToCall {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for AskToCall {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Ask to call", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
