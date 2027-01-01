//! What the form of a flow begins with.

use blank_protocol::{call, whatsapp::ByName};
use gpui::Context;

use super::{FlowForm, FlowStart};
use crate::whatsapp::template_form::asking::ask;

impl FlowForm {
    /// Reads what the form begins with.
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) {
        let (name, is_copy) = match self.start.clone() {
            FlowStart::New => return,
            FlowStart::Edit(name) => (name, false),
            FlowStart::Copy(name) => (name, true),
        };
        let asked = ByName { name };
        ask::<call::WhatsAppFlow, _>(&self.frame, asked, cx, move |this, found, cx| {
            if let Some(found) = found {
                this.flow = found.flow;
                if is_copy {
                    this.flow.name.push_str(", copy");
                }
                this.check();
                this.read_columns(cx);
                cx.notify();
            }
        });
    }
}
