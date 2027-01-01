//! The Templates tab: every template, with search and filters.

pub mod panel;

use blank_ui::icons;
use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView, TemplateStart};

/// All templates.
pub struct TemplatesView {
    frame: Frame,
}

impl TemplatesView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
    }
}

impl PlaceView for TemplatesView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.frame
                .opens(
                    "create-template",
                    "Create template",
                    Place::TemplateForm {
                        start: TemplateStart::New,
                    },
                )
                .icon(icons::PLUS)
                .into_any_element(),
        ]
    }
}

impl Render for TemplatesView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
