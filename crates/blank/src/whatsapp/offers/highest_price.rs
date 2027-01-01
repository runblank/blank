//! The highest price the owner pays for a delivered offer.

use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, TemplateKey, parts::Dialog};

/// The window that sets a highest price.
pub struct HighestPrice {
    frame: Frame,
    focus: FocusHandle,
}

impl HighestPrice {
    pub fn new(_template: Option<TemplateKey>, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for HighestPrice {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for HighestPrice {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new("Highest price", &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
