//! What the list of flows reads, and when.

use blank_core::ListQuery;
use blank_protocol::call;
use gpui::Context;

use super::list::FlowList;
use crate::whatsapp::parts::{ask, list_asked};

impl FlowList {
    /// What is searched now.
    fn query(&self, cx: &Context<Self>) -> ListQuery {
        let words = self.find.read(cx).words(cx);
        ListQuery {
            search: (!words.is_empty()).then(|| words.to_string()),
            ..ListQuery::default()
        }
    }

    /// Reads the first page for other words or another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.toward = None;
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Reads the page shown, and shows it from its top when it is another one.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        let order = self.table.read(cx).order().cloned();
        let asked = list_asked(self.query(cx), order.as_ref(), &self.pages, cx);
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppFlows, _>(&frame, asked, cx, |this, page, cx| {
            this.came(page, cx);
        });
    }
}
