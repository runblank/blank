//! One template beside the list: the phone, how it stands and what can be done.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, TemplateKey, parts::SidePanel};

/// The side panel of one template.
pub struct TemplatePanel {
    template: TemplateKey,
    frame: Frame,
}

impl TemplatePanel {
    pub fn new(template: TemplateKey, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { template, frame }
    }
}

impl PlaceView for TemplatePanel {}

impl Render for TemplatePanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.template.name.clone(), move |_, cx| {
            frame.close_side(cx)
        })
    }
}
