//! The Campaigns tab: every campaign, with search and filters.

pub mod panel;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView};

/// All campaigns.
pub struct CampaignsView;

impl CampaignsView {
    pub fn new(_frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for CampaignsView {}

impl Render for CampaignsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
