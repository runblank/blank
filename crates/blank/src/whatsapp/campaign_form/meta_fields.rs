//! The fields for who of the audience gets a campaign, and for what Meta has to know when it
//! chooses.

use blank_protocol::whatsapp::LooksFor as AtMeta;
use blank_ui::{PickChoice, PickList, PickListEvent, PickListSize, Segmented, SegmentedEvent};
use blank_whatsapp::{LooksFor, MetaChooses};
use gpui::{App, Context, Entity, SharedString, Subscription, Window, prelude::*};

use super::CampaignForm;
use crate::whatsapp::campaigns::panel::chosen::goal;

/// The two answers to who gets it.
const EVERYONE: &str = "everyone";
const META: &str = "meta";

/// What Meta can look for.
const DELIVERIES: &str = "deliveries";
const LINK_TAPS: &str = "link taps";

/// Stands for no campaign at all among those to leave people out of.
const NOBODY: &str = "";

pub struct MetaFields {
    pub who: Entity<Segmented>,
    pub looks_for: Entity<Segmented>,
    pub leave_out: Entity<PickList>,
    /// The campaigns that are offered there.
    offered: Vec<String>,
    _heard: [Subscription; 3],
}

/// What the fields show.
pub struct Shown<'a> {
    pub chooses: Option<&'a MetaChooses>,
    pub earlier: Vec<String>,
    /// It was submitted.
    pub submitted: bool,
}

impl MetaFields {
    pub fn new(window: &mut Window, cx: &mut Context<CampaignForm>) -> Self {
        let two = |choices: [(&'static str, &'static str); 2], cx: &mut App| {
            let choices = choices.map(|(key, words)| PickChoice::new(key, words));
            let field = |cx: &mut Context<Segmented>| Segmented::new(cx).like_field().tall().full();
            cx.new(|cx| field(cx).with_choices(choices.to_vec()))
        };
        let who = two([(EVERYONE, "Everyone"), (META, "Meta chooses")], cx);
        let goals = [
            (DELIVERIES, goal(AtMeta::MostDeliveries)),
            (LINK_TAPS, goal(AtMeta::MostLinkTaps)),
        ];
        let looks_for = two(goals, cx);
        let list = |choices: Vec<PickChoice>, window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                PickList::new(window, cx)
                    .with_choices(choices)
                    .with_no_none()
                    .with_size(PickListSize::Tall)
            })
        };
        let leave_out = list(vec![PickChoice::new(NOBODY, "Nobody")], window, cx);
        let heard = [
            cx.subscribe(&who, |this, _, event, cx| {
                let SegmentedEvent::Picked(who) = event;
                match who == META {
                    true => this.let_meta_choose(),
                    false => this.leave_to_everyone(),
                }
                this.changed(cx);
            }),
            cx.subscribe(&looks_for, |this, _, event, cx| {
                let SegmentedEvent::Picked(goal) = event;
                let taps = goal == LINK_TAPS;
                this.set_by_meta(cx, |chooses| {
                    chooses.looks_for = match taps {
                        true => LooksFor::LinkTaps,
                        false => LooksFor::Deliveries,
                    };
                });
            }),
            cx.subscribe(&leave_out, |this, _, event, cx| {
                if let PickListEvent::Picked(Some(out)) = event {
                    let out = Some(out.to_string()).filter(|out| out != NOBODY);
                    this.set_by_meta(cx, |chooses| chooses.leave_out_campaign = out);
                }
            }),
        ];
        Self {
            who,
            looks_for,
            leave_out,
            offered: Vec::new(),
            _heard: heard,
        }
    }

    /// Puts into the fields what stands in the form.
    pub fn show(&mut self, shown: &Shown, cx: &mut App) {
        let chosen = if shown.chooses.is_some() {
            META
        } else {
            EVERYONE
        };
        let all = |keys: [&'static str; 2]| match shown.submitted {
            true => keys.map(SharedString::from).to_vec(),
            false => Vec::new(),
        };
        self.who.update(cx, |who, cx| {
            who.set_chosen(Some(chosen.into()), cx);
            who.set_off(all([EVERYONE, META]), cx);
        });
        let Some(chooses) = shown.chooses else {
            return;
        };
        let goal = match chooses.looks_for {
            LooksFor::Deliveries => DELIVERIES,
            LooksFor::LinkTaps => LINK_TAPS,
        };
        self.looks_for.update(cx, |looks_for, cx| {
            looks_for.set_chosen(Some(goal.into()), cx);
            looks_for.set_off(all([DELIVERIES, LINK_TAPS]), cx);
        });
        self.show_leave_out(chooses.leave_out_campaign.as_deref(), &shown.earlier, cx);
    }

    fn show_leave_out(&mut self, chosen: Option<&str>, earlier: &[String], cx: &mut App) {
        let mut names = vec![NOBODY.to_string()];
        names.extend(earlier.iter().cloned());
        // One that is left out already stays, also when it is long ago.
        let chosen = chosen.unwrap_or(NOBODY);
        if !names.iter().any(|name| name == chosen) {
            names.push(chosen.to_string());
        }
        if self.offered != names {
            let choices = names.iter().map(|name| match name.as_str() {
                NOBODY => PickChoice::new(NOBODY, "Nobody"),
                name => PickChoice::new(name.to_string(), name.to_string()),
            });
            let choices = choices.collect();
            self.leave_out
                .update(cx, |list, cx| list.set_choices(choices, cx));
            self.offered = names;
        }
        choose(&self.leave_out, chosen, cx);
    }
}

fn choose(list: &Entity<PickList>, key: &str, cx: &mut App) {
    list.update(cx, |list, cx| {
        if list.chosen() != Some(key) {
            list.set_chosen(Some(key.to_string().into()), cx);
        }
    });
}

/// What somebody does in the fields.
impl CampaignForm {
    fn set_by_meta(&mut self, cx: &mut Context<Self>, set: impl FnOnce(&mut MetaChooses)) {
        if let Some(chooses) = &mut self.written.meta_chooses {
            set(chooses);
            self.changed(cx);
        }
    }
}
