//! A campaign where Meta chooses who of the audience gets it: what the form knows about it, and
//! what is wrong with it.

use blank_protocol::whatsapp::CampaignState;
use blank_whatsapp::{
    BudgetIs, Category, LooksFor, MetaChooses, ValueFrom,
    rules::values::{Takes, slots},
};

use super::{CampaignForm, values::moment, when::GoesOut};
use crate::whatsapp::{
    campaigns::panel::chosen::is_live,
    parts::{When, month::days_after},
};

/// A campaign begins after so many days at this time, until somebody says otherwise, and ends
/// after these.
const BEGINS: (i64, &str) = (2, "10:00");
const ENDS: (i64, &str) = (6, "20:00");

/// What the form knows about offers that Meta sends its own way.
#[derive(Default)]
pub struct ByMeta {
    /// Somebody accepted the terms, and Meta can choose who gets an offer.
    pub sends: bool,
    pub chooses: bool,
    /// How the campaign stands at Meta, once it was submitted, and when it began.
    pub submitted: Option<(CampaignState, GoesOut)>,
    /// When it goes out to everyone, for when Meta doesn't choose any more.
    everyones: Option<GoesOut>,
    /// The end it had before it went on until somebody stops it.
    ended: Option<String>,
}

impl ByMeta {
    /// It has begun, so its begin can't be changed.
    pub fn is_live(&self) -> bool {
        self.submitted
            .as_ref()
            .is_some_and(|(state, _)| is_live(*state))
    }
}

/// When a campaign ends until somebody says otherwise.
fn first_end() -> String {
    moment(days_after(When::now().day(), ENDS.0), ENDS.1)
}

/// When it begins until somebody says otherwise.
pub fn first_begin() -> GoesOut {
    GoesOut {
        later: true,
        day: days_after(When::now().day(), BEGINS.0),
        time: BEGINS.1.to_string(),
    }
}

impl CampaignForm {
    /// Whether the campaign has an offer, and Meta sends offers for the business.
    pub fn is_offer(&self) -> bool {
        let template = self.written.template.as_ref();
        let offer = template.is_some_and(|template| template.category == Category::Marketing);
        offer && self.by_meta.sends
    }

    /// Whether Meta chooses who gets it.
    pub fn meta_chooses(&self) -> bool {
        self.written.meta_chooses.is_some()
    }

    /// Lets Meta choose who gets it.
    pub fn let_meta_choose(&mut self) {
        if self.meta_chooses() {
            return;
        }
        self.written.meta_chooses = Some(MetaChooses {
            looks_for: LooksFor::Deliveries,
            budget: 0.0,
            budget_is: BudgetIs::InTotal,
            ends: Some(first_end()),
            leave_out_campaign: None,
        });
        self.by_meta.everyones = Some(std::mem::replace(&mut self.goes_out, first_begin()));
        self.by_meta.ended = None;
        self.forget_products();
    }

    /// Sends it to everyone again.
    pub fn leave_to_everyone(&mut self) {
        if self.written.meta_chooses.take().is_some() {
            self.goes_out = self.by_meta.everyones.take().unwrap_or_default();
            self.forget_products();
        }
    }

    /// The template is another one.
    pub fn offer_changed(&mut self) {
        let can = self.is_offer() && self.by_meta.chooses;
        if !can && self.by_meta.submitted.is_none() {
            self.leave_to_everyone();
        }
    }

    /// Whether Meta picks the products in the value `key` for each person. The value is then
    /// kept empty.
    pub fn meta_picks(&self, key: &str) -> bool {
        let template = self
            .written
            .template
            .as_ref()
            .filter(|_| self.meta_chooses());
        template.is_some_and(|template| {
            let mut slots = slots(template).into_iter();
            slots.any(|slot| slot.key == key && picked(slot.takes))
        })
    }

    /// Products that somebody chose are none that Meta picks, and the other way around.
    fn forget_products(&mut self) {
        let slots = self.written.template.as_ref().map(slots);
        for slot in slots
            .into_iter()
            .flatten()
            .filter(|slot| picked(slot.takes))
        {
            let nothing = ValueFrom::Text(String::new());
            self.written.values.insert(slot.key, nothing);
        }
    }

    /// Lets it go on until somebody stops it, or ends it on a day again.
    pub fn set_open_end(&mut self, open: bool) {
        let Some(chooses) = &mut self.written.meta_chooses else {
            return;
        };
        match (open, chooses.ends.is_some()) {
            (true, true) => self.by_meta.ended = chooses.ends.take(),
            (false, false) => {
                let before = self.by_meta.ended.take();
                chooses.ends = Some(before.unwrap_or_else(first_end));
            }
            _ => {}
        }
    }
}

/// Whether Meta can pick what the value has to be.
fn picked(takes: Takes) -> bool {
    matches!(takes, Takes::Product | Takes::Products)
}
