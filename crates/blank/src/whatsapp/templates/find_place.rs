//! Finding the page that holds a template which was opened from somewhere else.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::whatsapp::{ListOf, TemplateOf, TemplatePage};
use gpui::{AsyncApp, Context, Entity};

use super::list::{TemplateList, key_of};
use crate::{
    store::Store,
    whatsapp::{
        TemplateKey,
        parts::{TemplateSource, When, asked::day_written, month::days_after},
    },
};

/// The column the list is in the order of at first, the newest first.
pub(super) const EDITED: &str = "edited_at";

impl TemplateList {
    /// Goes to the page that holds the template beside the list. The page shown stays when the
    /// search and the filters leave the template out, or when the list is in another order.
    pub(super) fn find_place(&mut self, cx: &mut Context<Self>) {
        let order = self.table.read(cx).order();
        let newest_first = order.is_some_and(|order| order.key == EDITED && order.falls);
        let store = self.frame.store().filter(|_| newest_first).cloned();
        let Some((store, template)) = store.zip(self.beside.clone()) else {
            return;
        };
        let find = ListQuery {
            sort: Some(SortBy {
                column: EDITED.to_string(),
                descending: true,
            }),
            ..self.query(None, cx)
        };
        let size = self.pages.read(cx).limit();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = page_of(&store, &template, find, size, cx).await;
            this.update(cx, |this, cx| {
                this.reading = None;
                let Some(page) = found else {
                    return this.read(false, cx);
                };
                this.pages.update(cx, |pages, cx| {
                    pages.set_total(page.list.total, cx);
                    pages.show_row(page.list.from, cx);
                });
                this.came(page, cx);
                let marked = this.marked();
                this.table.update(cx, |table, cx| table.mark(marked, cx));
            })
            .ok();
        }));
    }
}

/// The page of `size` rows that holds a template. Only the rows of the day it was edited on
/// are looked through: how many are newer is counted by the server.
async fn page_of(
    store: &Entity<Store>,
    template: &TemplateKey,
    find: ListQuery,
    size: u64,
    cx: &mut AsyncApp,
) -> Option<TemplatePage> {
    let of = TemplateOf {
        name: template.name.clone(),
        language: template.language.clone(),
    };
    let edited_at = cx
        .update(|cx| store.template(of, cx))?
        .await
        .ok()??
        .edited_at;
    let mut newer = find.clone();
    newer.filters.push(Filter {
        column: EDITED.to_string(),
        keep: Vec::new(),
        from: Some(day_written(days_after(When::at(edited_at).day(), 1))),
        to: None,
    });
    let read = async |find, from, count, cx: &mut AsyncApp| {
        let asked = ListOf { find, from, count };
        let page = cx.update(|cx| store.templates(asked, cx));
        page?.await.ok()
    };
    let newer = read(newer, 0, 1, cx).await?.list.total;
    let mut from = newer / size * size;
    loop {
        let page = read(find.clone(), from, size, cx).await?;
        let rows = &page.list.rows;
        if rows.iter().any(|line| key_of(line) == *template) {
            return Some(page);
        }
        if rows.last().is_none_or(|last| last.edited_at < edited_at) {
            return None;
        }
        from += size;
    }
}
