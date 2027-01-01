//! What the window reads, and when.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{FlowLine, ListOf, Listed},
};
use gpui::Context;

use super::SendFlow;
use crate::whatsapp::parts::ask;

impl SendFlow {
    /// Reads the page shown, from its top.
    pub(super) fn read_page(&mut self, cx: &mut Context<Self>) {
        self.from_top = true;
        self.read(cx);
    }

    /// Reads the page shown. What is chosen stays.
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        let published = Filter {
            column: "state".to_string(),
            keep: vec!["published".to_string()],
            from: None,
            to: None,
        };
        let pages = self.pages.read(cx);
        let asked = ListOf {
            find: ListQuery {
                filters: vec![published],
                ..ListQuery::default()
            },
            from: pages.offset(),
            count: pages.limit(),
        };
        let frame = self.frame.clone();
        self.list_read = ask::<call::WhatsAppFlows, _>(&frame, asked, cx, |this, page, cx| {
            this.came(page, cx);
        });
    }

    fn came(&mut self, page: Listed<FlowLine>, cx: &mut Context<Self>) {
        let (rows, total) = (page.rows, page.total);
        if self
            .pages
            .update(cx, |pages, cx| pages.set_total(total, cx))
        {
            return self.read_page(cx);
        }
        self.rows = rows;
        self.total = Some(total);
        if std::mem::take(&mut self.from_top) {
            self.scroll.scroll_to_item(0);
        }
        self.choose_from_page(cx);
        cx.notify();
    }

    /// Chooses the first row of the page that came, unless a flow is chosen already.
    fn choose_from_page(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_none()
            && let Some(first) = self.rows.first()
        {
            self.choose(first.name.clone(), cx);
        }
    }
}
