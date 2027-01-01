//! The fields for who of the audience gets a campaign, and for what Meta has to know when it
//! chooses.

use blank_protocol::whatsapp::LooksFor as AtMeta;
use blank_ui::{
    PickChoice, PickList, PickListEvent, PickListSize, Segmented, SegmentedEvent, TickBox,
    TickBoxEvent,
};
use blank_whatsapp::{BudgetIs, LooksFor, MetaChooses};
use gpui::{App, Context, Entity, SharedString, Subscription, Window, prelude::*};

use super::{
    CampaignForm,
    values::{day_and_time, moment},
    when::from_today,
};
use crate::whatsapp::{
    campaigns::panel::chosen::goal,
    offers::price_fields::read,
    parts::{
        FormFieldEvent, FormText,
        moment_fields::{MomentFields, MomentPart},
    },
};

/// The two answers to who gets it.
const EVERYONE: &str = "everyone";
const META: &str = "meta";

/// What Meta can look for.
const DELIVERIES: &str = "deliveries";
const LINK_TAPS: &str = "link taps";

/// What a budget is for.
const IN_TOTAL: &str = "in total";
const EACH_DAY: &str = "each day";

/// Stands for no campaign at all among those to leave people out of.
const NOBODY: &str = "";

/// The times a campaign can begin and end at.
const TIMES: [&str; 8] = [
    "09:00", "10:00", "11:00", "12:00", "14:00", "16:00", "18:00", "20:00",
];

/// How many letters a highest price and a budget can have.
const LONGEST_PRICE: usize = 8;
const LONGEST_BUDGET: usize = 12;

pub struct MetaFields {
    pub who: Entity<Segmented>,
    pub price: Entity<FormText>,
    pub looks_for: Entity<Segmented>,
    pub leave_out: Entity<PickList>,
    /// The campaigns that are offered there.
    offered: Vec<String>,
    pub budget_is: Entity<PickList>,
    pub budget: Entity<FormText>,
    pub starts: MomentFields,
    pub ends: MomentFields,
    pub open_end: Entity<TickBox>,
    _heard: [Subscription; 7],
}

/// What the fields show.
pub struct Shown<'a> {
    pub chooses: Option<&'a MetaChooses>,
    pub earlier: Vec<String>,
    pub price: String,
    pub budget: String,
    /// The sign of the currency.
    pub sign: String,
    /// It was submitted, and has begun.
    pub submitted: bool,
    pub live: bool,
    /// The names of the fields with a mistake in them.
    pub bad: [bool; 2],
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
        let spans = [(IN_TOTAL, "In total"), (EACH_DAY, "Each day")];
        let spans = spans.map(|(key, words)| PickChoice::new(key, words));
        let budget_is = list(spans.to_vec(), window, cx);
        let amount = |most: usize, window: &mut Window, cx: &mut App| {
            cx.new(|cx| FormText::with_input(window, cx, |input| input.with_max_length(most)))
        };
        let price = amount(LONGEST_PRICE, window, cx);
        let budget = amount(LONGEST_BUDGET, window, cx);
        let open_end = cx.new(|cx| TickBox::new(cx).with_label("Until I stop it"));
        let heard = [
            cx.subscribe(&who, |this, _, event, cx| {
                let SegmentedEvent::Picked(who) = event;
                match who == META {
                    true => this.let_meta_choose(),
                    false => this.leave_to_everyone(),
                }
                this.changed(cx);
            }),
            cx.subscribe(&price, |this, field, event, cx| {
                let text = field.read(cx).text(cx).to_string();
                if *event == FormFieldEvent::Changed && this.price_text() != text {
                    this.type_price(text, cx);
                }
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
            cx.subscribe(&budget_is, |this, _, event, cx| {
                if let PickListEvent::Picked(Some(span)) = event {
                    let each_day = span == EACH_DAY;
                    if !each_day {
                        this.set_open_end(false);
                    }
                    this.set_by_meta(cx, |chooses| {
                        chooses.budget_is = match each_day {
                            true => BudgetIs::EachDay,
                            false => BudgetIs::InTotal,
                        };
                    });
                }
            }),
            cx.subscribe(&budget, |this, field, event, cx| {
                let text = field.read(cx).text(cx).to_string();
                if *event == FormFieldEvent::Changed && this.budget_text() != text {
                    this.type_budget(text, cx);
                }
            }),
            cx.subscribe(&open_end, |this, _, TickBoxEvent::Changed(open), cx| {
                this.set_open_end(*open);
                this.changed(cx);
            }),
        ];
        let starts = |this: &mut CampaignForm, part, cx: &mut Context<CampaignForm>| {
            match part {
                MomentPart::Day(day) => this.goes_out.choose_day(day),
                MomentPart::Time(time) => this.goes_out.time = time,
            }
            let begins = this.goes_out.written();
            this.set_by_meta(cx, |chooses| chooses.starts = begins);
        };
        Self {
            who,
            price,
            looks_for,
            leave_out,
            offered: Vec::new(),
            budget_is,
            budget,
            starts: MomentFields::new(&TIMES, "", starts, window, cx),
            ends: MomentFields::new(&TIMES, "", CampaignForm::choose_end, window, cx),
            open_end,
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
        let amounts = [
            (&self.price, &shown.price, shown.bad[0]),
            (&self.budget, &shown.budget, shown.bad[1]),
        ];
        for (field, text, bad) in amounts {
            field.update(cx, |field, cx| {
                field.set_start(shown.sign.clone(), cx);
                if field.text(cx) != text {
                    field.set_text(text, cx);
                }
                field.set_bad(bad, cx);
            });
        }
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
        let span = match chooses.budget_is {
            BudgetIs::InTotal => IN_TOTAL,
            BudgetIs::EachDay => EACH_DAY,
        };
        choose(&self.budget_is, span, cx);
        self.starts.set_disabled(shown.live, cx);
        let open = chooses.ends.is_none();
        self.open_end.update(cx, |tick, cx| {
            if tick.is_ticked() != open {
                tick.set_ticked(open, cx);
            }
        });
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

    /// Closes the calendar that is open. Says whether one was.
    pub fn close_days(&self, cx: &mut App) -> bool {
        let mut days = [&self.starts.day, &self.ends.day].into_iter();
        let open = days.find(|day| day.read(cx).is_open());
        if let Some(day) = open {
            day.update(cx, |day, cx| day.close(cx));
        }
        open.is_some()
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

    /// Takes a highest price. One that the template doesn't allow is not kept.
    fn type_price(&mut self, text: String, cx: &mut Context<Self>) {
        let price = read(&text, self.currency());
        self.by_meta.price = Some(text);
        if self.wrong_price().is_none() {
            self.written.highest_price = Some(price);
        }
        self.changed(cx);
    }

    /// Takes a budget. One that can't be read is none.
    pub fn type_budget(&mut self, text: String, cx: &mut Context<Self>) {
        let budget = read(&text, self.currency()).max(0.0);
        self.by_meta.budget = Some(text);
        self.set_by_meta(cx, |chooses| chooses.budget = budget);
    }

    fn choose_end(&mut self, part: MomentPart, cx: &mut Context<Self>) {
        self.set_by_meta(cx, |chooses| {
            let Some((day, time)) = chooses.ends.as_deref().and_then(day_and_time) else {
                return;
            };
            let ends = match part {
                MomentPart::Day(day) => moment(from_today(day), time),
                MomentPart::Time(time) => moment(day, &time),
            };
            chooses.ends = Some(ends);
        });
    }
}
