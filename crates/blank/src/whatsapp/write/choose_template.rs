//! Choosing a template for one chat.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::Dialog};

/// The window that chooses a template and fills in its variables.
pub struct ChooseTemplate {
    frame: Frame,
    focus: FocusHandle,
}

impl ChooseTemplate {
    pub fn new(_chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for ChooseTemplate {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for ChooseTemplate {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Choose a template", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
