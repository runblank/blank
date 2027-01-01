//! Making and changing a campaign.

pub mod audience;
pub mod chosen;
pub mod columns;
pub mod people_words;

use gpui::{Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{CampaignStart, Frame, PlaceView};

/// The form of a campaign.
pub struct CampaignForm;

impl CampaignForm {
    pub fn new(_start: CampaignStart, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl PlaceView for CampaignForm {}

impl Render for CampaignForm {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
