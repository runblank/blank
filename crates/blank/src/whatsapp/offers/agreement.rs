//! The agreement Meta wants before a highest price.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView, parts::Dialog};

/// The window that sends the agreement to who signs it.
pub struct PriceAgreement {
    frame: Frame,
    focus: FocusHandle,
}

impl PriceAgreement {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for PriceAgreement {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for PriceAgreement {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new(Place::PriceAgreement.title(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
