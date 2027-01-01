//! What the list of calls reads, and when.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{CallsOf, ListName},
};
use gpui::{Context, SharedString};

use super::{
    list::CallList,
    rows::{NOT_TAKEN, put_in_order, value_name},
};
use crate::whatsapp::parts::{
    TemplateSource, ask, list_asked, query_asked, values_asked, values_offered,
};

impl CallList {
    /// What is searched and filtered now.
    fn query(&self, beside: Option<&str>, cx: &Context<Self>) -> ListQuery {
        query_asked(&self.find, &self.filters, beside, cx)
    }

    /// Reads the first page for another tab, other words, filters or another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Reads the page shown, and shows it from its top when it is another one.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        let order = self.table.read(cx).order().cloned();
        let list = list_asked(self.query(None, cx), order.as_ref(), &self.pages, cx);
        let asked = CallsOf {
            missed: self.missed,
            list,
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppCalls, _>(&frame, asked, cx, |this, page, cx| {
            this.came(page, cx);
        });
    }

    /// Reads the values the filter `key` offers.
    pub(super) fn read_values(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        let mut query = self.query(Some(key), cx);
        if self.missed {
            // The values of a column are those of every call, and not only of the tab.
            query.filters.push(Filter {
                column: "kind".to_string(),
                keep: NOT_TAKEN.map(str::to_string).to_vec(),
                from: None,
                to: None,
            });
        }
        let asked = values_asked(ListName::Calls, key, query);
        let store = self.frame.store();
        let read = store.and_then(|store| store.values(asked, cx));
        let key = key.clone();
        self.values_read = read.map(|read| {
            cx.spawn(async move |this, cx| {
                let Ok(values) = read.await else {
                    tracing::warn!("the values of a filter could not be read");
                    return;
                };
                let mut values = values_offered(values, |value| value_name(&key, value));
                put_in_order(&key, &mut values);
                this.update(cx, |this, cx| {
                    let filters = &this.filters;
                    filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
                })
                .ok();
            })
        });
    }
}
