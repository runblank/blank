//! Sending the link of a group to people.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::Dialog};

/// The window that chooses who gets the link.
pub struct SendGroupLink {
    frame: Frame,
    focus: FocusHandle,
}

impl SendGroupLink {
    pub fn new(_group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for SendGroupLink {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for SendGroupLink {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Send the link", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
