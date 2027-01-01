//! Saving a flow as a draft.

use blank_whatsapp::rules::flow::LONGEST_LABEL;
use gpui::{Context, Task};

use super::{
    FlowForm,
    draft::{Kept, keep_as},
};
use crate::whatsapp::Place;

/// What a flow is called that is saved without a name.
const NO_NAME: &str = "No name";
/// What its message says until somebody writes something else.
const MESSAGE: &str = "Please fill in this form.";

/// The flow is being saved.
#[derive(Default)]
pub struct Finishing {
    /// Missing while a picture is still on its way to the workspace.
    task: Option<Task<()>>,
}

impl FlowForm {
    /// Saves the flow. Its panel shows after that.
    pub(super) fn finish(&mut self, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        self.refused.clear();
        self.fill_in();
        self.finishing = Some(Finishing::default());
        self.finish_when_due(cx);
        cx.notify();
    }

    /// Puts something in the places that nobody filled in.
    fn fill_in(&mut self) {
        let flow = &mut self.flow;
        if flow.name.trim().is_empty() {
            flow.name = NO_NAME.to_string();
        }
        if flow.text.trim().is_empty() {
            flow.text = MESSAGE.to_string();
        }
        if flow.label.trim().is_empty() {
            let start: String = flow.name.trim().chars().take(LONGEST_LABEL).collect();
            flow.label = start.trim_end().to_string();
        }
    }

    /// Goes on with saving once all pictures are in the workspace.
    pub(super) fn finish_when_due(&mut self, cx: &mut Context<Self>) {
        let waits = |doing: &&mut Finishing| doing.task.is_none();
        if self.pictures.is_busy() || self.finishing.as_mut().filter(waits).is_none() {
            return;
        }
        let Some(store) = self.frame.store().cloned() else {
            self.finishing = None;
            return;
        };
        let keeping = self.draft.hold();
        let task = cx.spawn(async move |this, cx| {
            if let Some(keeping) = keeping {
                keeping.await;
            }
            let sent = this.update(cx, |this, _| (this.to_send(), this.draft.name.clone()));
            let Ok((flow, was)) = sent else {
                return;
            };
            let kept = cx.update(|cx| keep_as(store.clone(), flow.clone(), was, cx));
            let kept = kept.await;
            this.update(cx, |this, cx| {
                this.finishing = None;
                cx.notify();
                if matches!(kept, Kept::Saved(_)) {
                    return this.frame.open(Place::Flow { flow: flow.name }, cx);
                }
                this.saved(flow.clone(), &kept, cx);
                if let Kept::Refused(refused) = kept {
                    this.refused = refused;
                }
            })
            .ok();
        });
        if let Some(doing) = &mut self.finishing {
            doing.task = Some(task);
        }
    }
}
