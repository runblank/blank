//! The Campaigns tab: every campaign, with search and filters.

pub mod panel;

use blank_ui::icons;
use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{CampaignStart, Frame, Place, PlaceView};

/// All campaigns.
pub struct CampaignsView {
    frame: Frame,
}

impl CampaignsView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
    }
}

impl PlaceView for CampaignsView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.frame
                .opens(
                    "new-campaign",
                    "New campaign",
                    Place::CampaignForm {
                        start: CampaignStart::New,
                    },
                )
                .icon(icons::PLUS)
                .into_any_element(),
        ]
    }
}

impl Render for CampaignsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
