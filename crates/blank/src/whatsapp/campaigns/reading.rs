//! What the list of campaigns reads, and when.

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{CampaignLine, CampaignTab, CampaignsOf, ListOf, Listed},
};
use gpui::{Context, Task};

use super::list::CampaignList;
use crate::whatsapp::parts::list_asked;

impl CampaignList {
    /// Reads the first page for another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Asks for a part of the list.
    pub(super) fn ask(
        &self,
        list: ListOf,
        cx: &Context<Self>,
    ) -> Option<Task<anyhow::Result<Listed<CampaignLine>>>> {
        let asked = CampaignsOf {
            tab: CampaignTab::All,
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
        let list = list_asked(ListQuery::default(), order.as_ref(), &self.pages, cx);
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
}
