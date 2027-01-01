//! Making and changing an ad greeting.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The form of an ad greeting.
pub struct GreetingForm;

impl GreetingForm {
    pub fn new(_greeting: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for GreetingForm {}

impl Render for GreetingForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
