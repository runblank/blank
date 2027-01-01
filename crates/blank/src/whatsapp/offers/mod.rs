//! Offers: what Meta may change in them, their price and who gets them.

pub mod agreement;
pub mod changed;
pub mod example;
pub mod highest_price;
pub mod results;
pub mod sign_up;
pub mod sign_up_fields;
pub mod sign_up_form;
pub mod sign_ups;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// The settings of all offers.
pub struct OffersView;

impl OffersView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for OffersView {}

impl Render for OffersView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
