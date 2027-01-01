//! The flow in the form and in the workspace. It is read again when somebody else changed it,
//! such as an AI that makes it while the form stands open.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ByName, FlowFound, ListOf},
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
    /// When the newest draft was written that stood there before the form was opened.
    before: Option<i64>,
}

/// What kinds of parts stand on the screens.
fn kinds(flow: &Flow) -> Vec<Vec<FlowPartKind>> {
    let of = |screen: &FlowScreen| screen.parts.iter().map(|part| part.kind).collect();
    flow.screens.iter().map(of).collect()
}

impl Draft {
    /// A draft that is nowhere yet.
    pub fn new(kept: Flow) -> Self {
        Self {
            name: None,
            kept,
            before: None,
        }
    }
}

impl FlowForm {
    /// Reads what the form begins with.
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) {
        match self.start.clone() {
            FlowStart::New => self.look_for_written(cx),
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

    /// Opens a draft that was written while the form stood open, such as by an AI. Those
    /// that were there before are opened from the list.
    fn look_for_written(&mut self, cx: &mut Context<Self>) {
        let drafts = Filter {
            column: "state".to_string(),
            keep: vec!["draft".to_string()],
            from: None,
            to: None,
        };
        let newest = ListOf {
            find: ListQuery {
                filters: vec![drafts],
                ..ListQuery::default()
            },
            from: 0,
            count: 1,
        };
        ask::<call::WhatsAppFlows, _>(&self.frame, newest, cx, |this, page, cx| {
            let line = page.rows.into_iter().next();
            let written = line.as_ref().map_or(i64::MIN, |line| line.edited_at);
            let before = *this.draft.before.get_or_insert(written);
            if let Some(line) = line.filter(|_| written > before)
                && this.draft.name.is_none()
            {
                this.read_draft(line.name, cx);
            }
        });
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
        let begun = self.draft.name.is_none() && self.draft.kept != self.to_send();
        if begun && self.start == FlowStart::New {
            // Somebody began to make something of their own.
            return;
        }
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
        match self.draft.name.clone() {
            Some(name) => self.read_draft(name, cx),
            None if self.start == FlowStart::New => self.look_for_written(cx),
            None => {}
        }
    }

    /// The flow as the workspace can keep it.
    pub(super) fn to_send(&self) -> Flow {
        let mut flow = self.flow.clone();
        flow.name = flow.name.trim().to_string();
        self.pictures.without_uploads(&mut flow);
        flow
    }
}
