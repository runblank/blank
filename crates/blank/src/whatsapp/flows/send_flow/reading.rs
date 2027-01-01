//! What the window reads, and when.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ByName, FlowLine, ListOf, Listed},
};
use gpui::Context;

use super::SendFlow;
use crate::whatsapp::{parts::ask, write::to_whom::ToWhom};

impl SendFlow {
    /// Reads who gets it.
    pub(super) fn read_chat(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let to = ToWhom::read(store, &self.chat, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let to = to.await;
            this.update(cx, |this, cx| {
                this.to = to;
                cx.notify();
            })
            .ok();
        }));
    }

    /// What is looked for. Empty when nothing is.
    fn words(&self, cx: &Context<Self>) -> String {
        let fields = self.fields.as_ref();
        fields.map_or_else(String::new, |fields| {
            fields.find.read(cx).words(cx).to_string()
        })
    }

    /// Reads the first page for other words.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.toward = None;
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read_page(cx);
    }

    /// Reads the page shown, from its top.
    pub(super) fn read_page(&mut self, cx: &mut Context<Self>) {
        self.from_top = true;
        self.read(cx);
    }

    /// Reads the page shown. What is chosen and what was written stays.
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        let words = self.words(cx);
        let plain = words.is_empty();
        let published = Filter {
            column: "state".to_string(),
            keep: vec!["published".to_string()],
            from: None,
            to: None,
        };
        let pages = self.pages.read(cx);
        let asked = ListOf {
            find: ListQuery {
                sort: None,
                search: (!plain).then_some(words),
                filters: vec![published],
            },
            from: pages.offset(),
            count: pages.limit(),
        };
        let frame = self.frame.clone();
        self.list_read = ask::<call::WhatsAppFlows, _>(&frame, asked, cx, move |this, page, cx| {
            this.list_read = None;
            if plain {
                this.published = Some(page.total);
            }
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

    /// Chooses a row of the page that came, unless the flow chosen before stays. That one
    /// stays while nothing is looked for, also when it is on another page.
    fn choose_from_page(&mut self, cx: &mut Context<Self>) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            self.chosen = None;
            self.open = None;
            self.flow_read = None;
            return;
        };
        let stays = self.chosen.as_ref().is_some_and(|chosen| {
            self.words(cx).is_empty() || self.rows.iter().any(|line| line.name == *chosen)
        });
        let at = match self.toward.take() {
            Some(true) => 0,
            Some(false) => last,
            None if stays => return,
            None => 0,
        };
        self.scroll.scroll_to_item(at);
        self.choose(self.rows[at].name.clone(), cx);
    }

    /// Reads the whole of one flow. The one before it stays until this one is there.
    pub(super) fn read_flow(&mut self, name: String, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        let asked = ByName { name };
        self.flow_read = ask::<call::WhatsAppFlow, _>(&frame, asked, cx, |this, found, cx| {
            this.open = found.map(|found| found.flow);
            this.fill_in(cx);
            cx.notify();
        });
    }
}
