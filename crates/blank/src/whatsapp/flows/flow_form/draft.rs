//! The flow in the form and in the workspace. It is read again when somebody else changed it.

use blank_protocol::{
    call,
    whatsapp::{ByName, FlowFound},
};
use blank_whatsapp::{Flow, FlowPartKind, FlowScreen};
use gpui::Context;

use super::{FlowForm, FlowStart, merge::merge};
use crate::whatsapp::template_form::asking::ask;

/// The flow as the workspace has it.
pub struct Draft {
    /// Its name there. `None` while it isn't there.
    pub name: Option<String>,
    pub kept: Flow,
}

/// What kinds of parts stand on the screens.
fn kinds(flow: &Flow) -> Vec<Vec<FlowPartKind>> {
    let of = |screen: &FlowScreen| screen.parts.iter().map(|part| part.kind).collect();
    flow.screens.iter().map(of).collect()
}

impl Draft {
    /// A draft that is nowhere yet.
    pub fn new(kept: Flow) -> Self {
        Self { name: None, kept }
    }
}

impl FlowForm {
    /// Reads what the form begins with.
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) {
        match self.start.clone() {
            FlowStart::New => {}
            FlowStart::Edit(name) => self.read_draft(name, cx),
            FlowStart::Copy(name) => {
                let asked = ByName { name };
                ask::<call::WhatsAppFlow, _>(&self.frame, asked, cx, |this, found, cx| {
                    if let Some(found) = found {
                        this.flow = found.flow;
                        this.flow.name.push_str(", copy");
                        this.check();
                        this.read_columns(cx);
                        cx.notify();
                    }
                });
            }
        }
    }

    fn read_draft(&mut self, name: String, cx: &mut Context<Self>) {
        let asked = ByName { name };
        ask::<call::WhatsAppFlow, _>(&self.frame, asked, cx, |this, found, cx| {
            if let Some(found) = found {
                this.take(found, cx);
            }
        });
    }

    fn take(&mut self, found: FlowFound, cx: &mut Context<Self>) {
        self.draft.name = Some(found.flow.name.clone());
        self.take_over(found.flow, cx);
    }

    /// The workspace says this now. What was changed here since then stays.
    pub(super) fn take_over(&mut self, theirs: Flow, cx: &mut Context<Self>) {
        let before = kinds(&self.flow);
        merge(&mut self.flow, &self.draft.kept, &theirs);
        self.draft.kept = theirs;
        if kinds(&self.flow) != before {
            self.forget_parts();
            let last = self.flow.screens.len().saturating_sub(1);
            self.screen = self.screen.min(last);
            self.part = self.part.filter(|part| *part < self.part_count());
        }
        self.read_columns(cx);
        self.check();
        cx.notify();
    }

    /// Flows changed in the workspace.
    pub(super) fn read_again(&mut self, cx: &mut Context<Self>) {
        if let Some(name) = self.draft.name.clone() {
            self.read_draft(name, cx);
        }
    }
}
