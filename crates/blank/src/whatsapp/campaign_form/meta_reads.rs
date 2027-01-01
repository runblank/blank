//! What the form reads about offers that Meta sends its own way.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    Nothing, call,
    whatsapp::{CampaignLine, CampaignTab, CampaignsOf, ListOf, PricesOf},
};
use blank_whatsapp::Category;
use gpui::{Context, Task};

use super::CampaignForm;
use crate::whatsapp::parts::ask;

/// From how many days Meta says what an offer costs.
const PRICED_FROM: u32 = 7;

/// How many earlier campaigns there are to leave people out of, and among how many of the last
/// ones Blank looks for those that had an offer.
const MOST_EARLIER: usize = 12;
const LOOKED_AT: u64 = 50;

/// What was asked, and is being read.
#[derive(Default)]
pub struct Reads {
    asked: bool,
    offers: Option<Task<()>>,
    prices: Option<Task<()>>,
    earlier: Option<Task<()>>,
    parts: Option<Task<()>>,
}

impl CampaignForm {
    /// Asks what Meta can do with an offer, once the campaign has one.
    pub fn read_offers(&mut self, cx: &mut Context<Self>) {
        let template = self.written.template.as_ref();
        if !template.is_some_and(|template| template.category == Category::Marketing) {
            return;
        }
        if !std::mem::replace(&mut self.by_meta.reads.asked, true) {
            self.read_offers_again(cx);
            let asked = PricesOf {
                template: None,
                days: PRICED_FROM,
            };
            self.by_meta.reads.prices =
                ask::<call::WhatsAppPrices, _>(&self.frame, asked, cx, |this, prices, cx| {
                    this.by_meta.prices = prices;
                    cx.notify();
                });
            self.read_earlier(cx);
        }
    }

    /// Asks again whether Meta can choose who gets it.
    pub fn read_offers_again(&mut self, cx: &mut Context<Self>) {
        if !self.by_meta.reads.asked {
            return;
        }
        self.by_meta.reads.offers =
            ask::<call::WhatsAppOffers, _>(&self.frame, Nothing {}, cx, |this, offers, cx| {
                this.by_meta.sends = offers.terms_accepted_at.is_some();
                // A campaign where Meta chooses already stays one, or a click on its button would
                // suddenly send it to everyone.
                this.by_meta.chooses = offers.meta_chooses;
                cx.notify();
            });
    }

    /// Asks for the parts of the catalog that Meta can pick products from.
    pub fn read_parts(&mut self, cx: &mut Context<Self>) {
        self.by_meta.reads.parts =
            ask::<call::WhatsAppCatalogParts, _>(&self.frame, Nothing {}, cx, |this, parts, cx| {
                this.by_meta.parts = parts;
                cx.notify();
            });
    }

    /// Reads the last campaigns, and then which of their templates are offers.
    fn read_earlier(&mut self, cx: &mut Context<Self>) {
        let asked = CampaignsOf {
            tab: CampaignTab::Sent,
            list: ListOf {
                count: LOOKED_AT,
                ..ListOf::default()
            },
        };
        self.by_meta.reads.earlier =
            ask::<call::WhatsAppCampaigns, _>(&self.frame, asked, cx, |this, sent, cx| {
                this.read_templates_of(sent.rows, cx);
            });
    }

    fn read_templates_of(&mut self, sent: Vec<CampaignLine>, cx: &mut Context<Self>) {
        let names = sent.iter().filter_map(|line| line.template.as_ref());
        let mut names: Vec<String> = names.map(|template| template.name.clone()).collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return;
        }
        let only = |column: &str, keep: Vec<String>| Filter {
            column: column.to_string(),
            keep,
            from: None,
            to: None,
        };
        let offers = vec![Category::Marketing.name().to_string()];
        let asked = ListOf {
            find: ListQuery {
                filters: vec![only("category", offers), only("name", names)],
                ..ListQuery::default()
            },
            from: 0,
            count: blank_protocol::whatsapp::MOST_ROWS,
        };
        self.by_meta.reads.earlier =
            ask::<call::WhatsAppTemplates, _>(&self.frame, asked, cx, move |this, found, cx| {
                let offers = found.list.rows;
                let had_offer = |line: &CampaignLine| {
                    let of = line.template.as_ref();
                    let same = |name: &str, language: &str| {
                        of.is_some_and(|of| of.name == name && of.language == language)
                    };
                    offers
                        .iter()
                        .any(|offer| same(&offer.name, &offer.language))
                };
                let earlier = sent.into_iter().filter(had_offer);
                this.by_meta.earlier = earlier.take(MOST_EARLIER).collect();
                cx.notify();
            });
    }
}
