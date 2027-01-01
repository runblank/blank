//! Finding the page that holds a campaign which was opened from somewhere else.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::whatsapp::{CampaignLine, CampaignTab, CampaignsOf, ListOf, Listed};
use blank_protocol::{call, whatsapp::ByName};
use gpui::{AsyncApp, Context, Entity};

use super::list::CampaignList;
use crate::{
    store::Store,
    whatsapp::parts::{When, asked::day_written},
};

/// The column by which the newest campaigns come first.
const DAY: &str = "goes_out_at";

impl CampaignList {
    /// Goes to the page that holds the campaign beside the list. The page shown stays when the
    /// search and the filters leave the campaign out, or when the list is in another order.
    pub(super) fn find_place(&mut self, cx: &mut Context<Self>) {
        let order = self.table.read(cx).order();
        let newest_first = order.is_some_and(|order| order.key == DAY && order.falls);
        let store = self.frame.store().filter(|_| newest_first).cloned();
        let Some((store, name)) = store.zip(self.beside.clone()) else {
            return;
        };
        let find = ListQuery {
            sort: Some(SortBy {
                column: DAY.to_string(),
                descending: true,
            }),
            ..self.query(None, cx)
        };
        let (tab, size) = (self.tab, self.pages.read(cx).limit());
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = page_of(&store, name, tab, find, size, cx).await;
            this.update(cx, |this, cx| {
                this.reading = None;
                let Some(page) = found else {
                    return this.read(false, cx);
                };
                this.pages.update(cx, |pages, cx| {
                    pages.set_total(page.total, cx);
                    pages.show_row(page.from, cx);
                });
                this.came(page, cx);
                let marked = this.marked();
                this.table.update(cx, |table, cx| table.mark(marked, cx));
                this.catch_up(cx);
            })
            .ok();
        }));
    }
}

/// The page of `size` rows that holds a campaign. Only the rows of its own day are looked
/// through: how many come before them is counted by the server.
async fn page_of(
    store: &Entity<Store>,
    name: String,
    tab: CampaignTab,
    find: ListQuery,
    size: u64,
    cx: &mut AsyncApp,
) -> Option<Listed<CampaignLine>> {
    let asked = ByName { name: name.clone() };
    let campaign = cx.update(|cx| {
        let store = store.read(cx);
        store.whatsapp_ask::<call::WhatsAppCampaign>(asked, cx)
    });
    let at = campaign?.await.ok()??.line.at?;
    let read = async |find, from, count, cx: &mut AsyncApp| {
        let list = ListOf { find, from, count };
        let page = cx.update(|cx| {
            let store = store.read(cx);
            store.whatsapp_ask::<call::WhatsAppCampaigns>(CampaignsOf { tab, list }, cx)
        });
        page?.await.ok()
    };
    // The ones without a day come first, so the days up to this one are counted.
    let mut up_to_it = find.clone();
    up_to_it.filters.push(Filter {
        column: DAY.to_string(),
        keep: Vec::new(),
        from: None,
        to: Some(day_written(When::at(at).day())),
    });
    let up_to_it = read(up_to_it, 0, 1, cx).await?.total;
    let all = read(find.clone(), 0, 1, cx).await?.total;
    let mut from = all.saturating_sub(up_to_it) / size * size;
    loop {
        let page = read(find.clone(), from, size, cx).await?;
        if page.rows.iter().any(|line| line.name == name) {
            return Some(page);
        }
        let last = page.rows.last()?;
        if last.at.is_some_and(|last| last < at) {
            return None;
        }
        from += size;
    }
}
