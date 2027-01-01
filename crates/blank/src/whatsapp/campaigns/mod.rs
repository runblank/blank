//! The Campaigns tab: every campaign, with search and filters.

pub mod panel;
mod stopped;

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use blank_ui::icons;
use gpui::{AnyElement, Context, IntoElement, Render, Subscription, Task, Window, div, prelude::*};

use stopped::Held;

use crate::whatsapp::{CampaignStart, Frame, Place, PlaceView};

/// All campaigns.
pub struct CampaignsView {
    frame: Frame,
    /// Until when Meta has stopped every campaign, and the scheduled ones this keeps back.
    stopped_until: Option<i64>,
    held: Option<Held>,
    reading: Option<Task<()>>,
    _standing: Option<Subscription>,
}

impl CampaignsView {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store();
        let standing = store.map(|store| cx.observe(store, |this, _, cx| this.meet_standing(cx)));
        let mut this = Self {
            frame,
            stopped_until: None,
            held: None,
            reading: None,
            _standing: standing,
        };
        this.meet_standing(cx);
        this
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
                .disabled(self.stopped_until.is_some())
                .into_any_element(),
        ]
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Campaigns) {
            self.read_held(cx);
        }
    }
}

impl Render for CampaignsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(self.stopped(cx))
    }
}
