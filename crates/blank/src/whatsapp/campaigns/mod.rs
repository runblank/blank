//! The Campaigns tab: every campaign, with search and filters.

mod bar;
mod find_place;
mod list;
pub mod panel;
mod reading;
mod rows;
mod stopped;

pub use stopped::stopped_until;

use blank_protocol::whatsapp::{CampaignTab, Part, WhatsAppNews};
use blank_ui::icons;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Task, Window, div, prelude::*, px,
};

use list::CampaignList;
use stopped::Held;

use crate::whatsapp::{CampaignStart, Frame, Place, PlaceView};

/// All campaigns.
pub struct CampaignsView {
    frame: Frame,
    /// The tab that was asked for last.
    tab: CampaignTab,
    /// The campaign whose panel stands beside the list.
    beside: Option<String>,
    /// It needs a window, so it is made when it is first drawn.
    list: Option<Entity<CampaignList>>,
    /// Until when Meta has stopped every campaign, and the scheduled ones this keeps back.
    stopped_until: Option<i64>,
    held: Option<Held>,
    reading: Option<Task<()>>,
    _standing: Option<Subscription>,
}

impl CampaignsView {
    pub fn new(place: &Place, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store();
        let standing = store.map(|store| cx.observe(store, |this, _, cx| this.meet_standing(cx)));
        let mut this = Self {
            frame,
            tab: tab_of(place),
            beside: None,
            list: None,
            stopped_until: None,
            held: None,
            reading: None,
            _standing: standing,
        };
        this.meet_standing(cx);
        this
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<CampaignList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let (frame, beside) = (self.frame.clone(), self.beside.clone());
        let list = cx.new(|cx| CampaignList::new(frame, beside, window, cx));
        if self.tab != CampaignTab::All {
            list.update(cx, |list, cx| list.show_tab(self.tab, cx));
        }
        // The keys go through the rows from the start.
        window.focus(&list.focus_handle(cx), cx);
        self.list = Some(list.clone());
        list
    }
}

/// Which campaigns a place is about.
fn tab_of(place: &Place) -> CampaignTab {
    match place {
        Place::CampaignsIn(tab) => *tab,
        _ => CampaignTab::All,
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

    /// The tab of the title row shows every campaign again.
    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        self.tab = tab_of(place);
        if let Some(list) = &self.list {
            list.update(cx, |list, cx| list.show_tab(self.tab, cx));
        }
    }

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = match side {
            Some(Place::Campaign { campaign }) => Some(campaign.clone()),
            _ => None,
        };
        if let Some(list) = &self.list {
            let beside = self.beside.clone();
            list.update(cx, |list, cx| list.stand_beside(beside, cx));
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Campaigns) {
            self.read_held(cx);
            if let Some(list) = &self.list {
                list.update(cx, |list, cx| list.read_again(cx));
            }
        }
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        self.list.as_ref().map(|list| list.focus_handle(cx))
    }
}

impl Render for CampaignsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(window, cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(self.stopped(cx))
            .child(div().flex_1().min_h(px(0.0)).child(list))
    }
}
