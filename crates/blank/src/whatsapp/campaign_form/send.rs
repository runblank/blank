//! What the two buttons of the form do: keep the campaign as a draft, or send it, now or on a
//! day.

use blank_protocol::whatsapp::CampaignTab;
use blank_ui::Button;
use blank_whatsapp::{CampaignAction, ChangeCampaign, Refusal, SaveCampaign, StartCampaign};
use gpui::{AnyElement, App, AsyncApp, Context, Entity, prelude::*};

use super::{
    CampaignForm,
    keep::{NO_NAME, is_about_name, save_numbered},
};
use crate::{
    cloud_file::now_secs,
    store::Store,
    whatsapp::{Place, campaigns::stopped_until, parts::amount::count, write::send::run},
};

/// What becomes of the campaign.
struct Finish {
    written: SaveCampaign,
    /// What it is called in the workspace by now.
    was: Option<String>,
    /// It is scheduled there.
    scheduled: bool,
    /// It goes out, at this time or right away. `None` keeps it as a draft.
    start: Option<Option<String>>,
}

/// What came of it.
#[derive(Default)]
struct Finished {
    /// It is a draft now.
    moved: bool,
    /// The campaign as it was saved.
    saved: Option<SaveCampaign>,
    refused: Vec<Refusal>,
}

impl Finish {
    /// Where the campaign is found afterwards.
    fn goes_to(&self) -> Place {
        match &self.start {
            None => Place::CampaignsIn(CampaignTab::Drafts),
            Some(None) => Place::Campaigns,
            Some(Some(_)) => Place::CampaignsIn(CampaignTab::Scheduled),
        }
    }

    /// Does it, as far as nothing stands in the way.
    async fn run(self, store: &Entity<Store>, cx: &mut AsyncApp) -> Finished {
        let mut came = Finished::default();
        if let Some(campaign) = self.was.clone().filter(|_| self.scheduled) {
            let change = ChangeCampaign {
                campaign,
                action: CampaignAction::MoveToDrafts,
            };
            let moving = cx.update(|cx| run::<ChangeCampaign>(store, &change, cx));
            came.refused = moving.await;
            came.moved = came.refused.is_empty();
            if !came.moved {
                return came;
            }
        }
        let mut save = SaveCampaign {
            was: self.was,
            ..self.written
        };
        came.refused = if save.name.is_empty() {
            save.name = NO_NAME.to_string();
            save_numbered(store, &mut save, cx).await
        } else {
            cx.update(|cx| run::<SaveCampaign>(store, &save, cx)).await
        };
        if !came.refused.is_empty() {
            return came;
        }
        save.was = None;
        if let Some(at) = self.start {
            let campaign = save.name.clone();
            let start = StartCampaign { campaign, at };
            let starting = cx.update(|cx| run::<StartCampaign>(store, &start, cx));
            came.refused = starting.await;
        }
        came.saved = Some(save);
        came
    }
}

impl CampaignForm {
    /// Whether Meta has stopped the campaigns, so that none goes out.
    fn is_stopped(&self, cx: &App) -> bool {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        let until = standing.and_then(stopped_until);
        until.is_some_and(|until| until > now_secs() as i64)
    }

    /// The buttons at the right of the title.
    pub(super) fn finish_buttons(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let people = self.reached.people();
        let can_go = self.written.template.is_some()
            && people > 0
            && self.wrong_values().is_empty()
            && self.goes_out.wrong().is_none()
            && !self.is_stopped(cx);
        let last = self.reached.last().map_or(0, |reach| reach.gets_it);
        let words = match (self.goes_out.later, last) {
            (true, _) => format!("Schedule for {}", self.goes_out.day_in_words()),
            (false, 0) => "Send".to_string(),
            (false, people) => format!("Send to {}", count(people)),
        };
        let keep = match self.scheduled {
            true => "Move to drafts",
            false => "Save draft",
        };
        let working = self.finishing.is_some();
        let keep = Button::new("keep-campaign", keep)
            .quiet()
            .on_click(cx.listener(|this, _, _, cx| this.finish(false, cx)));
        let send = Button::new("send-campaign", words)
            .disabled(!can_go)
            .working(working)
            .on_click(cx.listener(|this, _, _, cx| this.finish(true, cx)));
        vec![keep.into_any_element(), send.into_any_element()]
    }

    /// Keeps the campaign as a draft, or sends it.
    fn finish(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().filter(|_| self.finishing.is_none()) else {
            return;
        };
        let store = store.clone();
        self.refused.clear();
        let written = self.written.save(None);
        let scheduled = self.scheduled;
        let start = send.then(|| self.goes_out.written());
        let keeping = self.draft.hold();
        self.finishing = Some(cx.spawn(async move |this, cx| {
            if let Some(keeping) = keeping {
                keeping.await;
            }
            let Ok(was) = this.update(cx, |this, _| this.draft.name.clone()) else {
                return;
            };
            let finish = Finish {
                written: written.clone(),
                was,
                scheduled,
                start,
            };
            let goes_to = finish.goes_to();
            let came = finish.run(&store, cx).await;
            this.update(cx, |this, cx| {
                this.finishing = None;
                this.finished(written, came, cx);
                if this.done {
                    this.frame.open(goes_to, cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn finished(&mut self, written: SaveCampaign, came: Finished, cx: &mut Context<Self>) {
        let Finished {
            moved,
            saved,
            refused,
        } = came;
        self.scheduled = self.scheduled && !moved;
        match saved {
            Some(saved) => self.draft.is_kept(saved),
            None => self.draft.is_refused(written, refused.clone()),
        }
        self.done = refused.is_empty();
        // What is wrong with the name stands under it.
        let others = refused.into_iter().filter(|why| !is_about_name(why));
        self.refused = others.collect();
        cx.notify();
    }
}
