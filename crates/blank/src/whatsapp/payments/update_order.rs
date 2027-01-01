//! Telling somebody how their order stands.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::Dialog};

/// The window that changes the state of one order.
pub struct UpdateOrder {
    frame: Frame,
    focus: FocusHandle,
}

impl UpdateOrder {
    pub fn new(_order: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for UpdateOrder {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for UpdateOrder {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Update the order", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
