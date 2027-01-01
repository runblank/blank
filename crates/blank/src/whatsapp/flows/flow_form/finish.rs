//! Saving a flow as a draft, and publishing it.

use blank_whatsapp::{PublishFlow, rules::flow::LONGEST_LABEL, stops};
use gpui::{Context, Task, point, px};

use super::{
    FlowForm,
    draft::{Kept, keep_as},
};
use crate::whatsapp::{Place, template_form::submit::run};

/// What a flow is called that is saved without a name.
const NO_NAME: &str = "No name";
/// What its message says until somebody writes something else.
const MESSAGE: &str = "Please fill in this form.";

/// The flow is being saved, and published after that.
pub struct Finishing {
    pub publish: bool,
    /// Missing while a picture is still on its way to the workspace.
    task: Option<Task<()>>,
}

impl FlowForm {
    /// Publishes the flow, or shows what is wrong with it.
    pub(super) fn publish(&mut self, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        if self.mistakes.submit().is_some() {
            self.refused.clear();
            cx.notify();
            return;
        }
        self.finish(true, cx);
    }

    /// Saves the flow, and publishes it when that is wanted. Its panel shows after that.
    pub(super) fn finish(&mut self, publish: bool, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        self.refused.clear();
        self.fill_in();
        self.finishing = Some(Finishing {
            publish,
            task: None,
        });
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
        let publish = self.finishing.as_ref().is_some_and(|doing| doing.publish);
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
            let mut kept = kept.await;
            let mut done = match &kept {
                Kept::Saved(saved) => !publish || !stops(&saved.mistakes),
                _ => false,
            };
            let mut refused = Vec::new();
            if done && publish {
                let name = PublishFlow {
                    name: flow.name.clone(),
                };
                let published = store.update(cx, |store, cx| run::<PublishFlow>(store, &name, cx));
                if let Err(why) = published.await {
                    done = false;
                    refused = why;
                }
            }
            if let Kept::Refused(why) = &mut kept {
                refused.append(why);
            }
            this.update(cx, |this, cx| {
                this.finishing = None;
                cx.notify();
                if done {
                    return this.frame.open(Place::Flow { flow: flow.name }, cx);
                }
                this.saved(flow.clone(), &kept, cx);
                let (placed, rest) = refused.into_iter().partition(|one| one.at.is_some());
                this.refused = rest;
                if !this.refused.is_empty() {
                    this.scroll.set_offset(point(px(0.0), px(0.0)));
                }
                let placed: Vec<_> = placed;
                if !placed.is_empty() {
                    this.draft.take_wrong(&flow, placed);
                    this.check();
                }
                this.mistakes.submit();
            })
            .ok();
        });
        if let Some(doing) = &mut self.finishing {
            doing.task = Some(task);
        }
    }
}
