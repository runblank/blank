//! When a number takes calls, and what happens when nobody answers.

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The call settings of one number.
pub struct CallSettings;

impl CallSettings {
    pub fn new(_number: String, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for CallSettings {}

impl Render for CallSettings {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
