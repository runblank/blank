//! Payments in Settings: the accounts that take them.

pub mod add;
pub mod ask;
pub mod update_order;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All accounts that take payments.
pub struct PaymentsView;

impl PaymentsView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for PaymentsView {}

impl Render for PaymentsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
