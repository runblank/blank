//! A campaign where Meta chooses who of the audience gets it: what the form knows about it, and
//! what is wrong with it.

use blank_protocol::whatsapp::{
    CampaignLine, CampaignState, LooksFor as AtMeta, MetaChooses as SetAtMeta, Prices,
};
use blank_whatsapp::{
    BudgetIs, Category, Clock, LooksFor, MetaChooses, Money, Refusal, ValueFrom,
    rules::{
        campaigns::{Known, check, has_link},
        values::{Takes, slots},
    },
};

use super::{
    CampaignForm, meta_fields::MetaFields, meta_reads::Reads, values::moment, when::GoesOut,
};
use crate::{
    cloud_file::now_secs,
    whatsapp::{
        campaigns::panel::chosen::is_live,
        offers::price_fields::read,
        parts::{When, month::days_after},
    },
};

/// A campaign begins after so many days at this time, until somebody says otherwise, and ends
/// after these.
const BEGINS: (i64, &str) = (2, "10:00");
const ENDS: (i64, &str) = (6, "20:00");

/// The names that the mistakes of the fields go by.
pub const BUDGET: &str = "meta_chooses.budget";
pub const LOOKS_FOR: &str = "meta_chooses.looks_for";
pub const STARTS: &str = "at";
pub const STOPS: &str = "meta_chooses.ends";
pub const PRICE: &str = "highest_price";
/// Those of what stands under the card of the audience.
pub const OF_AUDIENCE: [&str; 2] = ["audience", "values"];

/// What the form knows about offers that Meta sends its own way.
#[derive(Default)]
pub struct ByMeta {
    /// Somebody accepted the terms, and Meta can choose who gets an offer.
    pub sends: bool,
    pub chooses: bool,
    pub prices: Option<Prices>,
    /// Earlier campaigns with an offer, the last one first.
    pub earlier: Vec<CampaignLine>,
    /// How the campaign stands at Meta, once it was submitted, and when it began.
    pub submitted: Option<(CampaignState, GoesOut)>,
    /// When it goes out to everyone, for when Meta doesn't choose any more.
    everyones: Option<GoesOut>,
    /// The end it had before it went on until somebody stops it.
    ended: Option<String>,
    /// The budget and the highest price as they were typed.
    pub budget: Option<String>,
    pub price: Option<String>,
    pub fields: Option<MetaFields>,
    pub reads: Reads,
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

/// What Meta was told about a campaign, as the form writes it. A copy gets an end of its own.
pub fn written_by(set: &SetAtMeta, copy: bool) -> MetaChooses {
    let unit = Money::of(1.0, &set.budget.currency).map_or(1, |unit| unit.amount.max(1));
    let ends = set.ends.and_then(|ends| GoesOut::on(ends).written());
    MetaChooses {
        looks_for: match set.looks_for {
            AtMeta::MostDeliveries => LooksFor::Deliveries,
            AtMeta::MostLinkTaps => LooksFor::LinkTaps,
        },
        budget: set.budget.amount as f64 / unit as f64,
        budget_is: match set.each_day {
            true => BudgetIs::EachDay,
            false => BudgetIs::InTotal,
        },
        ends: if copy && ends.is_some() {
            Some(first_end())
        } else {
            ends
        },
        leave_out_campaign: set.leave_out.clone(),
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
        (self.by_meta.budget, self.by_meta.ended) = (None, None);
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
        self.by_meta.price = None;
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

    /// How many people Meta can choose from.
    pub fn to_choose_from(&self) -> u64 {
        self.reached.last().map_or(0, |reach| reach.gets_it)
    }

    /// What is wrong with a campaign where Meta chooses, as far as somebody has filled it in.
    pub fn wrong_by_meta(&self) -> Vec<Refusal> {
        let (Some(chooses), Some(template)) = (&self.written.meta_chooses, &self.written.template)
        else {
            return Vec::new();
        };
        let audience = self.written.audience.as_ref();
        let names = audience.map(|chosen| chosen.columns.names());
        let ends = chooses.ends.as_ref();
        let known = Known {
            people: self.to_choose_from(),
            name_columns: names.into_iter().flatten().collect(),
            has_link: has_link(template),
            now: now_secs() as i64,
            starts: Some(self.goes_out.at()),
            ends: ends.and_then(|ends| Clock::of(None).read(ends)),
            ..Known::default()
        };
        let counted = audience.is_some() && self.reached.last().is_some();
        let typed = self.by_meta.budget.as_ref();
        let mut wrong = check(&self.written.save(None), &known);
        wrong.retain(|refusal| match refusal.at.as_deref() {
            Some(LOOKS_FOR | STOPS | "values") => true,
            Some(STARTS) => !self.by_meta.is_live(),
            Some(BUDGET) => typed.is_some_and(|typed| !typed.trim().is_empty()),
            Some("audience") => counted,
            _ => false,
        });
        wrong
    }

    /// Whether Meta can get the campaign as it stands.
    pub fn can_submit(&self) -> bool {
        let chooses = self.written.meta_chooses.as_ref();
        let counted = self.reached.now().is_some() && self.to_choose_from() > 0;
        let paid = chooses.is_some_and(|chooses| chooses.budget > 0.0);
        counted && paid && self.wrong_by_meta().is_empty()
    }

    /// Whether Meta has to be told when it begins: not when it knows that already.
    pub fn begins_anew(&self) -> bool {
        let submitted = self.by_meta.submitted.as_ref();
        submitted.is_none_or(|(_, begins)| *begins != self.goes_out)
    }

    /// What is wrong with the highest price that was typed.
    pub fn wrong_price(&self) -> Option<Refusal> {
        let typed = self
            .by_meta
            .price
            .as_ref()
            .filter(|_| !self.meta_chooses())?;
        let template = self.written.template.as_ref().filter(|_| self.is_offer())?;
        let currency = self.currency();
        let known = Known {
            highest_price: Some(Money {
                amount: template.highest_price.as_ref()?.price,
                currency: currency.to_string(),
            }),
            ..Known::default()
        };
        let mut campaign = self.written.save(None);
        campaign.highest_price = Some(read(typed, currency));
        let wrong = check(&campaign, &known);
        wrong
            .into_iter()
            .find(|refusal| refusal.at.as_deref() == Some(PRICE))
    }

    /// The currency that Meta takes its prices in. Empty while it isn't known.
    pub fn currency(&self) -> &str {
        let cost = self.reached.last().and_then(|reach| reach.cost.as_ref());
        let prices = self.by_meta.prices.as_ref().map(|prices| &prices.currency);
        cost.map(|cost| &cost.currency)
            .or(prices)
            .map_or("", String::as_str)
    }

    /// What one delivery costs about, in the smallest unit.
    pub fn each_costs(&self) -> Option<f64> {
        let reach = self.reached.last();
        let reach = reach.filter(|reach| !reach.at_most && reach.gets_it > 0);
        let known = reach.and_then(|reach| {
            let cost = reach.cost.as_ref()?;
            Some(cost.amount as f64 / reach.gets_it as f64)
        });
        let prices = self.by_meta.prices.as_ref();
        known
            .or(prices.map(|prices| prices.meta as f64))
            .filter(|each| *each > 0.0)
    }
}

/// Whether Meta can pick what the value has to be.
fn picked(takes: Takes) -> bool {
    matches!(takes, Takes::Product | Takes::Products)
}
