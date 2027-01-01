//! What the two buttons of the form do: keep the campaign as a draft, or send it, now or on a
//! day.

use std::collections::BTreeMap;

use blank_protocol::whatsapp::CampaignTab;
use blank_ui::Button;
use blank_whatsapp::{CampaignAction, ChangeCampaign, Refusal, SaveCampaign, StartCampaign};
use gpui::{AnyElement, App, AsyncApp, Context, Entity, Global, Point, prelude::*};

use super::{
    CampaignForm,
    keep::{NO_NAME, is_about_name, save_numbered},
    written::Written,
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

/// Why campaigns were not sent whose form was closed before that was known, by whose they are
/// and by their names. The form says it once it is opened again.
#[derive(Default)]
pub struct NotSent(BTreeMap<(String, String), Vec<Refusal>>);

impl Global for NotSent {}

/// Why the campaign of this name was not sent, when nobody has seen that yet.
pub fn not_sent(store: &Entity<Store>, name: &str, cx: &mut App) -> Vec<Refusal> {
    let key = (store.read(cx).whose(), name.to_string());
    let all = cx.has_global::<NotSent>();
    let found = all.then(|| cx.global_mut::<NotSent>().0.remove(&key));
    found.flatten().unwrap_or_default()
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
        let can_go = self.written.template.is_some()
            && self.wrong_values().is_empty()
            && !self.is_stopped(cx)
            && match self.meta_chooses() {
                true => self.can_submit(),
                false => {
                    let wrong = self.goes_out.wrong().or_else(|| self.wrong_price());
                    self.reached.people() > 0 && wrong.is_none()
                }
            };
        let submitted = self.by_meta.submitted.is_some();
        let last = self.reached.last().map_or(0, |reach| reach.gets_it);
        let words = match (self.goes_out.later, last) {
            _ if submitted => "Save changes".to_string(),
            _ if self.meta_chooses() => "Submit for review".to_string(),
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
        let keep = (!submitted).then(|| keep.into_any_element());
        keep.into_iter().chain([send.into_any_element()]).collect()
    }

    /// Keeps the campaign as a draft, or sends it. Not before it is here, or an empty one would
    /// be kept.
    fn finish(&mut self, send: bool, cx: &mut Context<Self>) {
        let busy = self.finishing.is_some() || self.beginning.is_some();
        let Some(store) = self.frame.store().filter(|_| !busy) else {
            return;
        };
        let store = store.clone();
        self.refused.clear();
        let (form, written) = (self.written.clone(), self.written.save(None));
        // Meta gets the changes of a campaign that it has already.
        let scheduled = self.scheduled && self.by_meta.submitted.is_none();
        let start = (send && self.begins_anew()).then(|| self.goes_out.written());
        let by_meta = send && self.meta_chooses();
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
            let goes_to = match by_meta {
                true => Place::Campaigns,
                false => finish.goes_to(),
            };
            let came = finish.run(&store, cx).await;
            let saved = came.saved.as_ref().filter(|_| by_meta);
            let beside = saved.map(|saved| Place::Campaign {
                campaign: saved.name.clone(),
            });
            this.update(cx, |this, cx| {
                this.finishing = None;
                this.finished(form, written, came, cx);
                if this.done {
                    this.frame.open(goes_to, cx);
                    if let Some(beside) = beside {
                        this.frame.open(beside, cx);
                    }
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn finished(
        &mut self,
        form: Written,
        written: SaveCampaign,
        came: Finished,
        cx: &mut Context<Self>,
    ) {
        let Finished {
            moved,
            saved,
            refused,
        } = came;
        self.scheduled = self.scheduled && !moved;
        match saved {
            Some(saved) => self.draft.is_kept(saved, form),
            None => self.draft.is_refused(written, refused.clone()),
        }
        self.done = refused.is_empty();
        if !self.done {
            // What is wrong stands at the top.
            self.scroll.set_offset(Point::default());
        }
        if self.frame.is_gone()
            && let (false, Some(name), Some(store)) =
                (self.done, &self.draft.name, self.frame.store())
        {
            let key = (store.read(cx).whose(), name.clone());
            let all = &mut cx.default_global::<NotSent>().0;
            all.insert(key, refused.clone());
        }
        // What is wrong with the name stands under it.
        let others = refused.into_iter().filter(|why| !is_about_name(why));
        self.refused = others.collect();
        cx.notify();
    }
}
