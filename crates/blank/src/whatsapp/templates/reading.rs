//! What the list of templates reads, and when.

use blank_core::ListQuery;
use blank_protocol::whatsapp::TemplatePage;
use gpui::Context;

use super::list::TemplateList;
use crate::whatsapp::parts::{TemplateSource, list_asked};

impl TemplateList {
    /// Reads the first page for another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Reads the page shown, and shows it from its top when it is another one.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        let order = self.table.read(cx).order().cloned();
        let asked = list_asked(ListQuery::default(), order.as_ref(), &self.pages, cx);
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
        let (rows, from_top) = (self.rows.len(), std::mem::take(&mut self.from_top));
        self.table
            .update(cx, |table, cx| table.set_rows(rows, None, from_top, cx));
        cx.notify();
    }
}
