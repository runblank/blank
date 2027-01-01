//! What a chooser reads, and when.

use blank_core::{Filter, ListQuery};
use blank_protocol::whatsapp::{ListName, TemplatePage};
use gpui::{Context, SharedString, Window};

use super::TemplateChooser;
use crate::whatsapp::parts::{list_asked, query_asked, values_asked, values_offered};

impl TemplateChooser {
    /// The active templates this chooser may offer, before anybody narrows them.
    fn offered(&self) -> Vec<Filter> {
        let active = Filter {
            column: "state".to_string(),
            keep: vec!["active".to_string()],
            from: None,
            to: None,
        };
        let mut offered = vec![active];
        offered.extend(self.why.only.iter().cloned());
        offered
    }

    /// What is searched and filtered, over the templates it may offer.
    fn query(&self, beside: Option<&str>, cx: &Context<Self>) -> ListQuery {
        let mut query = query_asked(&self.find, &self.filters, beside, cx);
        query.filters.extend(self.offered());
        query
    }

    /// Reads the first page of what is searched and filtered now.
    pub(super) fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read_page(window, cx);
    }

    /// Reads the page shown, from its top.
    pub(super) fn read_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = list_asked(self.query(None, cx), None, &self.pages, cx);
        let Some(page) = self.source.templates(asked, cx) else {
            return;
        };
        self.list_read = Some(cx.spawn_in(window, async move |this, cx| {
            let page = page.await;
            this.update_in(cx, |this, window, cx| {
                this.list_read = None;
                match page {
                    Ok(page) => this.came(page, window, cx),
                    Err(_) => tracing::warn!("the templates could not be read"),
                }
            })
            .ok();
        }));
    }

    fn came(&mut self, page: TemplatePage, window: &mut Window, cx: &mut Context<Self>) {
        let total = page.list.total;
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read_page(window, cx);
        }
        self.rows = page.list.rows;
        self.total = Some(total);
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    /// Reads the values the filter `key` offers.
    pub(super) fn read_values(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        let asked = values_asked(ListName::Templates, key, self.query(Some(key), cx));
        let (read, key) = (self.source.values(asked, cx), key.clone());
        self.values_read = read.map(|read| {
            cx.spawn(async move |this, cx| {
                let Ok(values) = read.await else {
                    tracing::warn!("the values of a filter could not be read");
                    return;
                };
                let values = values_offered(values, |value| value.to_string().into());
                this.update(cx, |this, cx| {
                    let filters = &this.filters;
                    filters.update(cx, |filters, cx| filters.set_values(&key, values, cx));
                })
                .ok();
            })
        });
    }
}
