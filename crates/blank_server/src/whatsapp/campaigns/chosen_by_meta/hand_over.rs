//! Hands a campaign over to Meta: the list of its people, and a template of its own with the
//! budget, which Meta reviews before anybody gets it.

use std::{
    collections::HashSet,
    sync::{Mutex, PoisonError},
};

use blank_db::{Database, WhatsAppBy, WhatsAppCampaign, WhatsAppNumber, WhatsAppTemplate};
use blank_protocol::whatsapp::{LooksFor, MetaChooses};
use blank_whatsapp::{Chooses, ChosenTemplate, LooksFor as Looks, Refusal};

use super::{AtMeta, asked_of, values_of, write};
use crate::whatsapp::{files::wont_work, functions::broke, templates};

/// The campaigns that are being handed over right now, by name. Nobody else touches these.
#[derive(Default)]
pub(crate) struct Handing(Mutex<HashSet<String>>);

/// One of them, until it is dropped.
pub(super) struct Alone<'a>(&'a Handing, String);

impl Handing {
    /// Nothing when somebody hands it over already.
    pub(super) fn begin(&self, campaign: &str) -> Option<Alone<'_>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let first = all.insert(campaign.to_string());
        first.then(|| Alone(self, campaign.to_string()))
    }
}

impl Drop for Alone<'_> {
    fn drop(&mut self) {
        let mut all = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.remove(&self.1);
    }
}

/// What Meta is told about whom it chooses and for how long.
pub(super) fn chooses(asked: &MetaChooses, number: &WhatsAppNumber, list: &str) -> Chooses {
    Chooses {
        number: number.meta_id.clone().unwrap_or_default(),
        list: list.to_string(),
        looks_for: match asked.looks_for {
            LooksFor::MostDeliveries => Looks::Deliveries,
            LooksFor::MostLinkTaps => Looks::LinkTaps,
        },
        budget: asked.budget.amount,
        each_day: asked.each_day,
        starts: asked.starts,
        ends: asked.ends,
    }
}

/// The template of a campaign as Meta fills it in by itself.
pub(super) fn template_of(
    row: &WhatsAppCampaign,
    template: &WhatsAppTemplate,
    names: &[String],
) -> Result<ChosenTemplate, Refusal> {
    let whole = templates::template(template);
    let chosen = ChosenTemplate::new(&whole, &values_of(row), names);
    chosen.ok_or_else(|| wont_work("template", &template.name))
}

/// Keeps what Meta has of a campaign.
async fn keep(
    db: &Database,
    campaign: &str,
    change: impl FnOnce(&mut WhatsAppCampaign, &mut AtMeta) + Send + 'static,
) -> Result<(), Vec<Refusal>> {
    let change = move |row: &mut WhatsAppCampaign| {
        let mut at_meta = AtMeta::of(row);
        change(row, &mut at_meta);
        if let Some(asked) = asked_of(row) {
            write(row, &asked, &at_meta);
        }
    };
    let kept = db.change_whatsapp_row(WhatsAppBy::Blank, &[campaign], change);
    kept.await.map(drop).map_err(broke)
}
