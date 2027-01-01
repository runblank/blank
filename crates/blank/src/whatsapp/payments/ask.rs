//! Asking for a payment in a chat.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::Dialog};

/// The window that asks one person for a payment.
pub struct AskForPayment {
    frame: Frame,
    focus: FocusHandle,
}

impl AskForPayment {
    pub fn new(
        _chat: String,
        _order: Option<String>,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for AskForPayment {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for AskForPayment {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Ask for a payment", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
