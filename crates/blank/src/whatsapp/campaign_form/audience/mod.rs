//! Choosing who gets a campaign.

pub mod filters;
pub mod people;
pub mod rows;
mod ticks;

use blank_protocol::whatsapp::TemplateOf;
use gpui::{App, Context, FocusHandle, IntoElement, Render, Window};

use super::chosen::Chosen;
use crate::whatsapp::{Frame, Place, PlaceView, parts::Dialog};

/// What people are chosen for.
#[derive(Clone, Default)]
pub struct AudienceFor {
    /// The name of the number it goes out from, and the template. Both decide who is left out.
    pub number: String,
    pub template: Option<TemplateOf>,
    /// Who is chosen already.
    pub chosen: Option<Chosen>,
}

/// The window that chooses people from the lists.
pub struct Audience {
    frame: Frame,
    focus: FocusHandle,
}

impl Audience {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            focus: cx.focus_handle(),
        }
    }
}

impl PlaceView for Audience {
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }
}

impl Render for Audience {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        Dialog::new(Place::Audience.title(), &self.focus, move |_, cx| {
            frame.close_dialog(cx)
        })
    }
}
