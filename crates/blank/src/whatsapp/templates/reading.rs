//! What the list of templates reads, and when.

use blank_core::ListQuery;
use blank_protocol::whatsapp::{ListName, TemplatePage};
use gpui::{Context, SharedString};

use super::{
    bar::{put_in_order, value_name},
    list::{Known, TemplateList},
};
use crate::whatsapp::parts::{
    TemplateSource, amount::count, list_asked, query_asked, values_asked, values_offered,
};

impl TemplateList {
    /// What is searched and filtered now.
    pub(super) fn query(&self, beside: Option<&str>, cx: &Context<Self>) -> ListQuery {
        query_asked(&self.find, &self.filters, beside, cx)
    }

    /// Reads the first page for other words, filters or another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.toward = None;
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Reads the page shown, and shows it from its top when it is another one.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        let order = self.table.read(cx).order().cloned();
        let asked = list_asked(self.query(None, cx), order.as_ref(), &self.pages, cx);
        let store = self.frame.store();
        let Some(page) = store.and_then(|store| store.templates(asked, cx)) else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let page = page.await;
            this.update(cx, |this, cx| {
                this.reading = None;
                match page {
                    Ok(page) => this.came(page, cx),
                    Err(_) => tracing::warn!("the templates could not be read"),
                }
            })
            .ok();
        }));
    }

    /// Takes the page that was read.
    pub(super) fn came(&mut self, page: TemplatePage, cx: &mut Context<Self>) {
        let total = page.list.total;
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read(true, cx);
        }
        self.rows = page.list.rows;
        self.known = Some(Known {
            total,
            all: page.list.all,
            most: page.most,
            read_at: page.read_at,
        });
        self.note_used(cx);
        let marked = self.marked();
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        self.table
            .update(cx, |table, cx| table.set_rows(rows, marked, from_top, cx));
        if let Some(down) = self.toward.take()
            && let Some(last) = rows.checked_sub(1)
        {
            let row = if down { 0 } else { last };
            self.table.update(cx, |table, cx| table.mark(Some(row), cx));
            self.open_row(row, cx);
        }
        cx.notify();
    }

    /// Says under the list how much of Meta's limit is used.
    fn note_used(&mut self, cx: &mut Context<Self>) {
        let coming = self
            .standing(cx)
            .is_some_and(|now| now.templates_coming.is_some());
        let known = self.known.filter(|known| known.most > 0 && !coming);
        let words = known.map(|known| {
            let (all, most) = (count(known.all), count(known.most));
            format!("{all} of {most} templates used").into()
        });
        self.pages.update(cx, |pages, cx| pages.set_note(words, cx));
    }

    /// Reads the values the filter `key` offers.
    pub(super) fn read_values(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        let asked = values_asked(ListName::Templates, key, self.query(Some(key), cx));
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
