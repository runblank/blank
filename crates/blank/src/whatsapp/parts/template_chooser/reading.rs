//! What a chooser reads, and when.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::whatsapp::{ListName, ListOf, TemplateOf, TemplatePage};
use gpui::{Context, SharedString, Window};

use super::{Reading, TemplateChooser, keys::named};
use crate::whatsapp::parts::{list_asked, query_asked, values_asked, values_offered};

/// How many of the templates used recently stand first.
const RECENT: u64 = 4;

impl TemplateChooser {
    /// The active templates this chooser may offer, before anybody narrows them.
    fn offered(&self) -> Vec<Filter> {
        let only = |column: &str, keep: String| Filter {
            column: column.to_string(),
            keep: vec![keep],
            from: None,
            to: None,
        };
        // The one that takes a group is filled in where its link is sent.
        let mut offered = vec![
            only("state", "active".to_string()),
            only("takes_group", false.to_string()),
        ];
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
        self.toward = None;
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read_page(window, cx);
    }

    /// Reads the page shown, from its top.
    pub(super) fn read_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read(None, true, window, cx);
    }

    /// Reads everything again, such as after a template changed. What is chosen and what
    /// stands in the fields stays.
    pub fn read_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let recent = ListOf {
            find: ListQuery {
                sort: Some(SortBy {
                    column: "used_at".to_string(),
                    descending: true,
                }),
                search: None,
                filters: self.offered(),
            },
            from: 0,
            count: RECENT,
        };
        let recent = self.source.templates(recent, cx);
        self.read(recent, false, window, cx);
    }

    /// Reads the page shown, and takes it together with the ones used recently, so that the
    /// list doesn't jump.
    fn read(
        &mut self,
        recent: Reading<TemplatePage>,
        from_top: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = list_asked(self.query(None, cx), None, &self.pages, cx);
        let Some(page) = self.source.templates(asked, cx) else {
            return;
        };
        self.list_read = Some(cx.spawn_in(window, async move |this, cx| {
            let page = page.await;
            let recent = match recent {
                Some(recent) => Some(recent.await),
                None => None,
            };
            this.update_in(cx, |this, window, cx| {
                this.list_read = None;
                if let Some(Ok(recent)) = recent {
                    this.active = Some(recent.list.total);
                    this.recent = recent.list.rows;
                    this.recent.retain(|line| line.used_at.is_some());
                }
                match page {
                    Ok(page) => this.came(page, from_top, window, cx),
                    Err(_) => tracing::warn!("the templates could not be read"),
                }
            })
            .ok();
        }));
    }

    fn came(
        &mut self,
        page: TemplatePage,
        from_top: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let total = page.list.total;
        let pages = &self.pages;
        if pages.update(cx, |pages, cx| pages.set_total(total, cx)) {
            return self.read_page(window, cx);
        }
        self.rows = page.list.rows;
        self.total = Some(total);
        if from_top {
            self.show_row(0, cx);
        }
        self.choose_from_page(window, cx);
        cx.notify();
    }

    /// Chooses a row of the page that came, unless the template chosen before stays. That one
    /// stays while the whole list is shown, also when it is on another page. A search leaves
    /// it only when it is found.
    fn choose_from_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows: Vec<TemplateOf> = self.rows_shown(cx).into_iter().map(named).collect();
        let Some(last) = rows.len().checked_sub(1) else {
            self.chosen = None;
            self.template_read = None;
            return self.opened(None, window, cx);
        };
        let stays = self
            .chosen
            .as_ref()
            .is_some_and(|chosen| self.is_plain(cx) || rows.contains(chosen));
        let at = match self.toward.take() {
            Some(true) => 0,
            Some(false) => last,
            None if stays => return,
            None => 0,
        };
        self.show_row(at, cx);
        self.choose(rows[at].clone(), window, cx);
    }

    /// Reads the whole of one template. The one before it stays until this one is there.
    pub(super) fn read_template(
        &mut self,
        template: TemplateOf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = self.source.template(template, cx);
        self.template_read = read.map(|read| {
            cx.spawn_in(window, async move |this, cx| {
                let found = read.await;
                this.update_in(cx, |this, window, cx| match found {
                    Ok(found) => this.opened(found.map(|found| found.template), window, cx),
                    Err(_) => tracing::warn!("a template could not be read"),
                })
                .ok();
            })
        });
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
