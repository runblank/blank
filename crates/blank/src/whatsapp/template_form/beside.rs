//! What the form has to know beside the template: whose phone shows it, which flows there are,
//! and what Meta may do with offers.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    Nothing, call,
    whatsapp::{Account, ByName, FlowLine, FlowState, ListOf, MOST_ROWS, Offers, PricesOf},
};
use blank_whatsapp::rules::address::COUNTRIES;
use gpui::Context;

use super::{TemplateForm, asking::ask};

/// Over how many days Meta's price is asked for.
const PRICE_DAYS: u32 = 28;

#[derive(Default)]
pub struct Beside {
    /// The name customers see.
    pub business: String,
    /// The calling code of the business, such as 44, when the form knows that country.
    pub country: String,
    /// The names of all published flows. Missing until they were read.
    pub flows: Option<Vec<String>>,
    /// The names of the flows that Meta stopped.
    pub stopped_flows: Vec<String>,
    pub offers: Option<Offers>,
    /// What Meta takes for an offer, in the smallest unit of a currency.
    pub meta_price: Option<(i64, String)>,
}

impl TemplateForm {
    pub(super) fn read_business(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, account, cx| {
            if let Some(account) = account {
                this.beside.business = business_name(&account);
                this.beside.country = country_code(&account).unwrap_or_default().to_string();
                this.check();
                cx.notify();
            }
        });
    }

    pub(super) fn read_offers(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppOffers, _>(&self.frame, Nothing {}, cx, |this, offers, cx| {
            this.beside.offers = Some(offers);
            cx.notify();
        });
        let prices = PricesOf {
            template: None,
            days: PRICE_DAYS,
        };
        ask::<call::WhatsAppPrices, _>(&self.frame, prices, cx, |this, prices, cx| {
            this.beside.meta_price = prices.map(|prices| (prices.meta, prices.currency));
            cx.notify();
        });
    }

    /// Reads the names of all flows that are published or that Meta stopped, one part after the
    /// other.
    pub(super) fn read_flows(&mut self, cx: &mut Context<Self>) {
        self.read_flows_from(Vec::new(), cx);
    }

    fn read_flows_from(&mut self, mut known: Vec<FlowLine>, cx: &mut Context<Self>) {
        let were_out = Filter {
            column: "state".to_string(),
            keep: vec!["published".to_string(), "stopped".to_string()],
            from: None,
            to: None,
        };
        let part = ListOf {
            find: ListQuery {
                filters: vec![were_out],
                ..ListQuery::default()
            },
            from: known.len() as u64,
            count: MOST_ROWS,
        };
        ask::<call::WhatsAppFlows, _>(&self.frame, part, cx, move |this, flows, cx| {
            let more = !flows.rows.is_empty();
            known.extend(flows.rows);
            if more && (known.len() as u64) < flows.total {
                this.read_flows_from(known, cx);
                return;
            }
            let (stopped, published): (Vec<FlowLine>, _) = known
                .into_iter()
                .partition(|flow| flow.state == FlowState::Stopped);
            let names = |flows: Vec<FlowLine>| flows.into_iter().map(|flow| flow.name).collect();
            this.beside.flows = Some(names(published));
            this.beside.stopped_flows = names(stopped);
            this.check();
            cx.notify();
        });
    }

    /// A button opens this flow from now on. Without words of its own it takes the flow's.
    pub(super) fn take_flow(&mut self, place: usize, flow: &str, cx: &mut Context<Self>) {
        let Some(button) = self.template.buttons.get_mut(place) else {
            return;
        };
        button.value = flow.to_string();
        let empty = button.text.trim().is_empty();
        self.changed(cx);
        if !empty {
            return;
        }
        let name = ByName {
            name: flow.to_string(),
        };
        ask::<call::WhatsAppFlow, _>(&self.frame, name, cx, move |this, found, cx| {
            let button = this.template.buttons.get_mut(place);
            if let Some((found, button)) = found.zip(button)
                && button.value == found.flow.name
                && button.text.trim().is_empty()
            {
                button.text = found.flow.label;
                this.changed(cx);
            }
        });
    }
}

/// The name customers see above a chat: that of the first number, or else the one at Meta.
pub fn business_name(account: &Account) -> String {
    let mut shown = account
        .numbers
        .iter()
        .filter_map(|it| it.shown_name.as_ref());
    shown.next().unwrap_or(&account.business).clone()
}

/// The calling code of the first number, when the form knows its country.
pub fn country_code(account: &Account) -> Option<&'static str> {
    let phone = account.numbers.first()?.number.phone.strip_prefix('+')?;
    let codes = COUNTRIES.iter().map(|country| country.code);
    codes
        .filter(|code| phone.starts_with(code))
        .max_by_key(|code| code.len())
}
