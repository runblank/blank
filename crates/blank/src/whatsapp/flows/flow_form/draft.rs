//! The draft of a flow. It is kept by itself while somebody writes, and read again when
//! somebody else changed it, such as an AI that makes it while the form stands open.

use std::time::Duration;

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ByName, FlowFound, FlowState, ListOf},
};
use blank_whatsapp::{
    Flow, FlowPartKind, FlowScreen, Refusal, SaveFlow, SavedFlow,
    rules::flow::{LONGEST_LABEL, LONGEST_NAME},
};
use gpui::{App, Context, Entity, Task};

use super::{
    FlowForm, FlowStart,
    merge::merge,
    words::{part_at, read},
};
use crate::{
    store::Store,
    whatsapp::{
        leaving::keep_trying,
        template_form::{
            asking::{ask, ask_until_it_comes},
            submit::{did_not_work, run},
        },
    },
};

/// Where the list that the answers go to stands in the form.
const SAVED_IN: &str = "answers_go_to";

/// How long after the last change a draft is kept.
const PAUSE: Duration = Duration::from_millis(700);
/// How long after it could not be kept it is tried again.
const AGAIN: Duration = Duration::from_secs(5);
/// How many numbers are tried behind a name that others have.
const MOST_NUMBERS: u32 = 50;

/// The flow as the workspace has it.
pub struct Draft {
    /// Its name there. `None` while it isn't there.
    pub name: Option<String>,
    pub kept: Flow,
    /// People can open it already, so it changes only when somebody says so.
    is_out: bool,
    /// Meta had it before, also when what was changed since isn't published yet. `None` until
    /// it was read.
    pub was_out: Option<bool>,
    /// Somebody changed something in the form that was not saved with a button since.
    pub touched: bool,
    /// The wait before it is kept.
    pause: Option<Task<()>>,
    /// Being kept. Gives the name it was kept under.
    keeping: Option<Task<Option<String>>>,
    /// It was changed while it was being kept.
    again: bool,
    /// It couldn't be kept the last time, and is tried again.
    lost: bool,
    /// What the workspace or Meta found wrong, with what stood in that place then.
    found_wrong: Vec<(Refusal, String)>,
    /// A name that another flow has.
    taken: Option<String>,
    /// When the newest draft was written that stood there before the form was opened.
    before: Option<i64>,
}

/// What came of keeping a draft.
pub enum Kept {
    Saved(Box<SavedFlow>),
    /// Another flow is called that.
    Taken,
    Refused(Vec<Refusal>),
}

/// What stands in the place that a mistake is about.
fn content(flow: &Flow, refusal: &Refusal) -> String {
    let at = refusal.at.as_deref().unwrap_or_default();
    if refusal.warns && at == SAVED_IN {
        // It is about a column that no question has.
        let columns: Vec<_> = flow.questions().map(|part| &part.column).collect();
        return format!("{:?} {columns:?}", flow.answers_go_to);
    }
    if at == SAVED_IN || at.ends_with(".column") {
        let column = part_at(flow, at).and_then(|part| part.column.as_ref());
        return format!("{:?} {column:?}", flow.answers_go_to);
    }
    match part_at(flow, at) {
        Some(part) => format!("{part:?}"),
        None => read(flow, at).unwrap_or_else(|| format!("{:?}", flow.screens)),
    }
}

/// A flow as somebody wrote it. The workspace calls the button of its message like the flow when
/// nobody named it, and so it has to change with the name.
fn as_written(mut flow: Flow) -> Flow {
    let name: String = flow.name.chars().take(LONGEST_LABEL).collect();
    if flow.label.trim() == name.trim() {
        flow.label.clear();
    }
    flow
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
            is_out: false,
            was_out: None,
            touched: false,
            pause: None,
            keeping: None,
            again: false,
            lost: false,
            found_wrong: Vec::new(),
            taken: None,
            before: None,
        }
    }

    /// Whether another flow has this name.
    pub fn is_taken(&self, name: &str) -> bool {
        let same = |taken: &String| taken.trim().eq_ignore_ascii_case(name.trim());
        self.taken.as_ref().is_some_and(same)
    }

    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// Keeps nothing more by itself. Gives what is being kept right now.
    pub fn hold(&mut self) -> Option<Task<Option<String>>> {
        self.pause = None;
        self.again = false;
        self.keeping.take()
    }

    /// Takes what was found wrong in `flow`, when it is about a place in it.
    pub fn take_wrong(&mut self, flow: &Flow, found: Vec<Refusal>) {
        let found = found.into_iter().map(|refusal| {
            let stood = content(flow, &refusal);
            (refusal, stood)
        });
        self.found_wrong = found.collect();
    }

    /// Takes what the list of the owner insists on and no question in `flow` asks for.
    fn take_not_asked_for(&mut self, flow: &Flow, why: Option<String>) {
        self.found_wrong.retain(|(refusal, _)| !refusal.warns);
        let why = why.map(|why| Refusal::at(SAVED_IN, why).warning());
        let found = why.map(|refusal| (refusal.clone(), content(flow, &refusal)));
        self.found_wrong.extend(found);
    }

    /// What was found wrong and still stands in `flow` like that.
    pub fn found_wrong(&self, flow: &Flow) -> impl Iterator<Item = &Refusal> {
        let found = self.found_wrong.iter();
        let found = found.filter(move |(refusal, stood)| content(flow, refusal) == *stood);
        found.map(|(refusal, _)| refusal)
    }
}

impl FlowForm {
    /// Reads what the form begins with.
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) {
        match self.start.clone() {
            FlowStart::New => self.look_for_written(cx),
            FlowStart::Edit(name) => {
                // An empty form would be taken for an empty flow.
                let asked = ByName { name };
                ask_until_it_comes::<call::WhatsAppFlow, _>(
                    &self.frame,
                    asked,
                    cx,
                    |this, found, cx| {
                        if this.draft.name.is_none() {
                            this.take_found(found, cx);
                        }
                    },
                );
            }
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
        ask::<call::WhatsAppFlow, _>(&self.frame, asked, cx, Self::take_found);
    }

    fn take_found(&mut self, found: Option<FlowFound>, cx: &mut Context<Self>) {
        let busy = self.draft.keeping.is_some() || self.finishing.is_some();
        if let Some(found) = found.filter(|_| !busy) {
            self.take(found, cx);
        }
    }

    fn take(&mut self, found: FlowFound, cx: &mut Context<Self>) {
        let begun = self.draft.name.is_none() && self.draft.kept != self.to_send();
        if begun && self.start == FlowStart::New {
            // Somebody began to make something of their own.
            return;
        }
        self.draft.is_out = found.state != FlowState::Draft;
        self.draft.was_out = Some(found.was_out);
        self.draft.name = Some(found.flow.name.clone());
        self.draft
            .take_not_asked_for(&found.flow, found.not_asked_for);
        self.take_over(as_written(found.flow), cx);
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

    /// Keeps the draft once nothing was changed for a moment.
    pub(super) fn keep_soon(&mut self, cx: &mut Context<Self>) {
        self.draft.touched = true;
        self.keep_after(PAUSE, cx);
    }

    fn keep_after(&mut self, pause: Duration, cx: &mut Context<Self>) {
        self.draft.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            this.update(cx, |this, cx| this.keep(cx)).ok();
        }));
    }

    /// Keeps the draft now, when it has a name that is free.
    fn keep(&mut self, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        if self.draft.keeping.is_some() {
            self.draft.again = true;
            return;
        }
        let Some(flow) = self.to_keep() else {
            self.draft.lost = false;
            cx.notify();
            return;
        };
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let kept = keep_as(store, flow.clone(), self.draft.name.clone(), cx);
        self.draft.keeping = Some(cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let saved = matches!(kept, Kept::Saved(_)).then(|| flow.name.clone());
            this.update(cx, |this, cx| this.kept(flow, kept, cx)).ok();
            saved
        }));
    }

    /// The flow as the workspace can keep it.
    pub(super) fn to_send(&self) -> Flow {
        let mut flow = self.flow.clone();
        flow.name = flow.name.trim().to_string();
        self.pictures.without_uploads(&mut flow);
        flow
    }

    /// What has to be kept, when something has to be and can be.
    fn to_keep(&self) -> Option<Flow> {
        let flow = self.to_send();
        let keeps = !self.draft.is_out && !flow.name.is_empty() && flow != self.draft.kept;
        keeps.then_some(flow)
    }

    fn kept(&mut self, sent: Flow, kept: Kept, cx: &mut Context<Self>) {
        self.draft.keeping = None;
        self.draft.lost = false;
        self.saved(sent.clone(), &kept, cx);
        if let Kept::Refused(refused) = kept {
            let placed: Vec<_> = refused.into_iter().filter(|one| one.at.is_some()).collect();
            if placed.is_empty() {
                self.draft.lost = true;
                self.keep_after(AGAIN, cx);
            } else {
                self.draft.take_wrong(&sent, placed);
                self.check();
            }
        } else if std::mem::take(&mut self.draft.again) {
            self.keep(cx);
        }
        cx.notify();
    }

    /// Takes what became of the flow that was sent.
    pub(super) fn saved(&mut self, sent: Flow, kept: &Kept, cx: &mut Context<Self>) {
        self.draft.taken = None;
        match kept {
            Kept::Saved(saved) => {
                self.draft.name = Some(saved.draft.name.clone());
                self.draft.is_out = false;
                self.draft.take_wrong(&sent, saved.mistakes.clone());
                self.draft.kept = sent;
                self.take_over(as_written(saved.draft.clone()), cx);
            }
            Kept::Taken => self.draft.taken = Some(sent.name),
            Kept::Refused(_) => {}
        }
        self.check();
    }

    /// Nobody looks at the form any more: what was changed last is kept too, also without a
    /// name or with one that others have.
    pub(super) fn left(&mut self, cx: &mut App) {
        let flow = self.to_send();
        let kept = self.draft.is_out || flow == self.draft.kept;
        let Some(store) = self.frame.store().filter(|_| self.draft.touched && !kept) else {
            return;
        };
        let (store, world) = (store.clone(), self.frame.world());
        let mut was = self.draft.name.clone();
        let keeping = self.draft.hold();
        cx.spawn(async move |cx| {
            // What is being kept right now comes first, and may give it another name.
            if let Some(keeping) = keeping {
                was = keeping.await.or(was);
            }
            // Without a name the workspace gives it one.
            keep_trying((&store, world), cx, async |cx| {
                let (mut flow, name) = (flow.clone(), flow.name.clone());
                for number in 2..=MOST_NUMBERS {
                    let keeps =
                        |cx: &mut App| keep_as(store.clone(), flow.clone(), was.clone(), cx);
                    let kept = cx.update(keeps);
                    match kept.await {
                        Kept::Saved(_) => return true,
                        Kept::Refused(why) => return why.iter().any(|why| why.at.is_some()),
                        Kept::Taken => {}
                    }
                    flow.name = numbered(&name, number);
                }
                true
            })
            .await;
        })
        .detach();
    }
}

/// The name with a number behind it, as long as a name may be.
fn numbered(name: &str, number: u32) -> String {
    let behind = format!(" {number}");
    let room = LONGEST_NAME - behind.len();
    name.chars().take(room).chain(behind.chars()).collect()
}

/// Saves `flow` in place of the one called `was`, unless another one has its name.
pub fn keep_as(store: Entity<Store>, flow: Flow, was: Option<String>, cx: &App) -> Task<Kept> {
    cx.spawn(async move |cx| {
        if was.as_ref() != Some(&flow.name) && !flow.name.is_empty() {
            let asked = ByName {
                name: flow.name.clone(),
            };
            let found = cx.update(|cx| {
                let store = store.read(cx);
                store.whatsapp_ask::<call::WhatsAppFlow>(asked, cx)
            });
            let Some(found) = found else {
                return Kept::Refused(did_not_work());
            };
            match found.await {
                Ok(None) => {}
                Ok(Some(_)) => return Kept::Taken,
                Err(_) => return Kept::Refused(did_not_work()),
            }
        }
        let save = SaveFlow {
            name: flow.name,
            answers_go_to: flow.answers_go_to,
            screens: flow.screens,
            text: flow.text,
            label: flow.label,
            was,
        };
        let saved = store.update(cx, |store, cx| run::<SaveFlow>(store, &save, cx));
        match saved.await {
            Ok(saved) => Kept::Saved(Box::new(saved)),
            Err(refused) => Kept::Refused(refused),
        }
    })
}
