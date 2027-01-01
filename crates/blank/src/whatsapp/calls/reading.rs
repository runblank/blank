//! What the list of calls reads, and when.

use blank_core::ListQuery;
use blank_protocol::{call, whatsapp::CallsOf};
use gpui::Context;

use super::list::CallList;
use crate::whatsapp::parts::{ask, list_asked};

impl CallList {
    /// Reads the first page for another order.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        self.pages.update(cx, |pages, cx| pages.restart(cx));
        self.read(true, cx);
    }

    /// Reads the page shown, and shows it from its top when it is another one.
    pub(super) fn read(&mut self, from_top: bool, cx: &mut Context<Self>) {
        self.from_top |= from_top;
        let order = self.table.read(cx).order().cloned();
        let list = list_asked(ListQuery::default(), order.as_ref(), &self.pages, cx);
        let asked = CallsOf {
            missed: false,
            list,
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppCalls, _>(&frame, asked, cx, |this, page, cx| {
            this.came(page, cx);
        });
    }
}
