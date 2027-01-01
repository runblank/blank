//! Who is in a group, beside its chat.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one group.
pub struct GroupInfo {
    frame: Frame,
}

impl GroupInfo {
    pub fn new(_group: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
    }
}

impl PlaceView for GroupInfo {}

impl Render for GroupInfo {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new("Group info", move |_, cx| frame.close_side(cx))
    }
}
