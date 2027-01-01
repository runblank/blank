//! Making and changing a sign-up link.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The form of a sign-up link.
pub struct SignUpForm;

impl SignUpForm {
    pub fn new(_link: Option<String>, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for SignUpForm {}

impl Render for SignUpForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
