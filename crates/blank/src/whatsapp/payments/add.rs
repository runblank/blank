//! Adding an account that takes payments.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView, parts::Dialog};

/// The window that adds an account.
pub struct AddPayments {
    frame: Frame,
    focus: FocusHandle,
}

impl AddPayments {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for AddPayments {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for AddPayments {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new(Place::AddPayments.title(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
