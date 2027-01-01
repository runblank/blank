//! Sending a flow in a chat.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::Dialog};

/// The window that chooses a flow for one chat.
pub struct SendFlow {
    frame: Frame,
    focus: FocusHandle,
}

impl SendFlow {
    pub fn new(_chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for SendFlow {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for SendFlow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Send a flow", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
