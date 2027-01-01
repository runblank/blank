//! One campaign beside the list: how it went and whom it did not reach.

use gpui::{Context, IntoElement, Render, Window};

use crate::whatsapp::{Frame, PlaceView, parts::SidePanel};

/// The side panel of one campaign.
pub struct CampaignPanel {
    campaign: String,
    frame: Frame,
}

impl CampaignPanel {
    pub fn new(campaign: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { campaign, frame }
    }
}

impl PlaceView for CampaignPanel {}

impl Render for CampaignPanel {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        SidePanel::new(self.campaign.clone(), move |_, cx| frame.close_side(cx))
    }
}
