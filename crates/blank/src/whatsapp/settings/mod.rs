//! WhatsApp in Settings: the numbers and what belongs to all of them.

mod attempt;
pub mod blocked;
pub mod connect;
mod doing;
pub mod move_number;
mod number_name;
pub mod profile;
mod steps;
mod where_used;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The connected numbers.
pub struct Numbers;

impl Numbers {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for Numbers {}

impl Render for Numbers {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
