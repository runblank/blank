//! Starting a chat with somebody from the lists or by number.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView, parts::Dialog};

/// The window that starts a chat.
pub struct NewChat {
    frame: Frame,
    focus: FocusHandle,
}

impl NewChat {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for NewChat {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for NewChat {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new(Place::NewChat.title(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
