//! What can be done with a campaign where Meta chooses who gets it: pause it, change it, and
//! end it for good.

use blank_protocol::whatsapp::CampaignState;
use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{CampaignAction, ChangeCampaign, EndCampaign, Function};
use gpui::{AnyElement, ClickEvent, Context, Entity, Subscription, Window, div, prelude::*};

use super::{CampaignPanel, chosen::is_live};
use crate::whatsapp::{
    CampaignStart, Place,
    links::question::{Confirmed, Question},
    parts::{Menu, MenuChoice, MenuEvent},
    write::send::run,
};

/// The menu under the dots, and what is asked before a campaign ends.
pub(super) struct More {
    menu: Entity<Menu>,
    question: Entity<Question>,
    _heard: [Subscription; 2],
}

impl CampaignPanel {
    /// The buttons of such a campaign.
    pub(super) fn chosen_actions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let shown = self.shown.as_ref().map(|shown| &shown.campaign);
        let Some(campaign) = shown.filter(|campaign| campaign.meta_chooses.is_some()) else {
            return Vec::new();
        };
        let state = campaign.line.state;
        let busy = self.sending.is_some();
        let name = self.campaign.clone();
        if state == CampaignState::Finished {
            let start = CampaignStart::Copy(name);
            let form = Place::CampaignForm { start };
            let copy = self.frame.opens("campaign-copy", "Duplicate", form);
            return vec![copy.plain().into_any_element()];
        }
        let pauses = match state {
            CampaignState::Sending => Some(("Pause", CampaignAction::Pause)),
            CampaignState::Paused => Some(("Resume", CampaignAction::Resume)),
            _ => None,
        };
        let pause = pauses.map(|(words, action)| {
            let button = Button::new("campaign-pause", words).plain().disabled(busy);
            let button = button.on_click(cx.listener(move |this, _, _, cx| {
                let campaign = this.campaign.clone();
                this.ask::<ChangeCampaign>(&ChangeCampaign { campaign, action }, cx);
            }));
            button.into_any_element()
        });
        let start = CampaignStart::Edit(name);
        let form = Place::CampaignForm { start };
        let change = self.frame.opens("campaign-change", "Change", form);
        let more = Button::new("campaign-more", "")
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .disabled(busy)
            .on_click(cx.listener(move |this, click, window, cx| {
                this.open_more(is_live(state), click, window, cx);
            }));
        let under = self.more(window, cx);
        let (menu, question) = (under.menu.clone(), under.question.clone());
        let more = div().relative().child(more).child(menu).child(question);
        let change = change.plain().disabled(busy).into_any_element();
        pause
            .into_iter()
            .chain([change, more.into_any_element()])
            .collect()
    }

    fn more(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &More {
        self.more.get_or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx));
            let question = cx.new(Question::new);
            let taken = cx.subscribe_in(&menu, window, |this, _, _: &MenuEvent, window, cx| {
                this.ask_to_end(window, cx);
            });
            let confirmed = cx.subscribe(&question, |this, _, _: &Confirmed, cx| {
                let campaign = this.campaign.clone();
                this.ask::<EndCampaign>(&EndCampaign { campaign }, cx);
            });
            More {
                menu,
                question,
                _heard: [taken, confirmed],
            }
        })
    }

    fn open_more(
        &mut self,
        is_live: bool,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines = vec![
            MenuChoice::new("end", end_words(is_live))
                .dangerous()
                .into(),
        ];
        let menu = self.more(window, cx).menu.clone();
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    fn ask_to_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.shown.as_ref().map(|shown| shown.campaign.line.state);
        let is_live = state.is_some_and(is_live);
        let words = if is_live {
            "Nobody else will get the message, and you can't start the campaign again."
        } else {
            "Nobody will get this message."
        };
        let question = self.more(window, cx).question.clone();
        question.update(cx, |question, cx| {
            question.ask(words, end_words(is_live), window, cx);
        });
    }

    /// Closes what is open under the dots. Returns whether something was.
    pub(super) fn close_more(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(More { menu, question, .. }) = &self.more else {
            return false;
        };
        let was_open = menu.read(cx).is_open();
        if was_open {
            menu.update(cx, |menu, cx| menu.close(cx));
        }
        question.update(cx, |question, cx| question.close(cx)) || was_open
    }

    /// Runs a function for the campaign, and says what stood in its way.
    pub(super) fn ask<F: Function>(&mut self, with: &F::With, cx: &mut Context<Self>)
    where
        F::Gives: Send + 'static,
    {
        let Some(store) = self.frame.store() else {
            return;
        };
        let asked = run::<F>(store, with, cx);
        self.refused = None;
        self.sending = Some(cx.spawn(async move |this, cx| {
            let refused = asked.await.into_iter().next();
            this.update(cx, |this, cx| {
                this.sending = None;
                this.refused = refused.map(|refusal| refusal.why.into());
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

fn end_words(is_live: bool) -> &'static str {
    if is_live {
        "End now"
    } else {
        "Cancel campaign"
    }
}
