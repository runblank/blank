//! What the list of campaigns reads, and when.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{CampaignLine, CampaignTab, CampaignsOf, ListName, ListOf, Listed},
};
use gpui::{Context, SharedString, Task};

use super::list::CampaignList;
use crate::whatsapp::parts::{
    TemplateSource, list_asked, query_asked, values_asked, values_offered,
};

/// The states of the campaigns in a tab, as their table has them. `None` for every state.
fn states(tab: CampaignTab) -> Option<Filter> {
    let states: &[&str] = match tab {
        CampaignTab::All => return None,
        CampaignTab::Scheduled => &["scheduled"],
        CampaignTab::Drafts => &["draft"],
        CampaignTab::Sent => &[
            "in review",
            "rejected",
            "sending",
            "held",
            "paused",
            "stopped",
            "finished",
        ],
    };
    Some(Filter {
        column: "state".to_string(),
        keep: states.iter().map(|state| state.to_string()).collect(),
        from: None,
        to: None,
    })
}

impl CampaignList {
    /// What is searched and filtered now.
    pub(super) fn query(&self, beside: Option<&str>, cx: &Context<Self>) -> ListQuery {
        query_asked(&self.find, &self.filters, beside, cx)
    }

    /// Reads the first page for another tab, other words, filters or another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.toward = None;
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Asks for a part of the tab.
    pub(super) fn ask(
        &self,
        list: ListOf,
        cx: &Context<Self>,
    ) -> Option<Task<anyhow::Result<Listed<CampaignLine>>>> {
        let asked = CampaignsOf {
            tab: self.tab,
            list,
        };
        let store = self.frame.store()?.read(cx);
        store.whatsapp_ask::<call::WhatsAppCampaigns>(asked, cx)
    }

    /// Reads the page shown again after something changed. While a campaign goes out that
    /// happens twice a second, so a page on its way is waited for.
    pub(super) fn read_again(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.stale = true;
        } else {
            self.read(false, cx);
        }
    }

    /// Reads the page shown, and shows it from its top when it is another one.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        self.stale = false;
        let order = self.table.read(cx).order().cloned();
        let list = list_asked(self.query(None, cx), order.as_ref(), &self.pages, cx);
        let Some(page) = self.ask(list, cx) else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            this.update(cx, |this, cx| {
                this.reading = None;
                match page {
                    Ok(page) => this.came(page, cx),
                    Err(_) => tracing::warn!("the campaigns could not be read"),
                }
                this.catch_up(cx);
            })
            .ok();
        }));
    }

    /// Reads the page again when something changed while it was being read.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) {
        if self.stale && self.reading.is_none() {
            self.read(false, cx);
        }
    }

    /// Reads the values the filter `key` offers.
    pub(super) fn read_values(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        let mut query = self.query(Some(key), cx);
        // The values of a column are those of every campaign, and not only of the tab.
        query.filters.extend(states(self.tab));
        let asked = values_asked(ListName::Campaigns, key, query);
        let store = self.frame.store();
        let read = store.and_then(|store| store.values(asked, cx));
        let key = key.clone();
        self.values_read = read.map(|read| {
            cx.spawn(async move |this, cx| {
                let Ok(values) = read.await else {
                    tracing::warn!("the values of a filter could not be read");
                    return;
                };
                let mut values = values_offered(values, |value| value.to_string().into());
                // A draft may have no audience yet.
                values.retain(|value| !value.key.is_empty());
                this.update(cx, |this, cx| {
                    let filters = &this.filters;
                    filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
                })
                .ok();
            })
        });
    }
}
