//! Moving a business on this computer up to Cloud and what Cloud says afterwards.

use std::time::Duration;

use blank_client::{Role, WorkspaceState};
use gpui::{Context, Task};

use crate::cloud::CloudWorkspace;
use crate::plan::CloudPlan;
use crate::store::{Phase, Store};

/// How often the app asks what Cloud says about this account.
const ME_EVERY: Duration = Duration::from_secs(3);

/// What a store keeps about moving its business to Cloud and about the plan it pays for.
pub struct MovingUp {
    /// The timer that asks the Cloud service what this account has, while one is set.
    poll: Option<Task<()>>,
    /// The workspace of which this account is the owner and that is not closed, when
    /// `me` named one and the business is still here on this computer.
    paid: Option<CloudWorkspace>,
    /// Whether that workspace's machine holds a business already, once known.
    held: Option<bool>,
}

impl Default for MovingUp {
    fn default() -> Self {
        Self::new()
    }
}

impl MovingUp {
    /// Nothing known and nothing asked yet.
    pub fn new() -> Self {
        Self {
            poll: None,
            paid: None,
            held: None,
        }
    }
}

/// Whether there is anything of a business in the workspace on this computer.
pub(crate) fn local_has_something(store: &Store) -> bool {
    !store.lists().is_empty()
        || !store.page_summaries().is_empty()
        || store
            .today()
            .iter()
            .any(|item| item.state == blank_core::ItemState::Approved)
        || !store.turns().is_empty()
}

impl Store {
    /// Starts asking `me` again every few seconds while this computer is signed in and
    /// the business is still on this computer. Replaces any earlier timer.
    pub(crate) fn schedule_me_poll(&mut self, cx: &mut Context<Self>) {
        self.moving_up.poll = None;
        if self.is_on_cloud() || !self.signed_in_on_this_computer() {
            return;
        }
        self.moving_up.poll = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ME_EVERY).await;
            this.update(cx, |store, cx| {
                if store.is_on_cloud() || !store.signed_in_on_this_computer() {
                    store.moving_up.poll = None;
                    return;
                }
                store.ask_me(cx);
                if !store.cloud.asking_me {
                    store.schedule_me_poll(cx);
                }
            })
            .ok();
        }));
    }

    /// Takes what `me` says with the business still on this computer: remembers whether
    /// this account pays for a workspace of its own.
    pub(crate) fn note_me(&mut self, cx: &mut Context<Self>) {
        let paid = self.cloud.me_answer.as_ref().and_then(|me| {
            me.workspace
                .as_ref()
                .filter(|workspace| {
                    workspace.role == Role::Admin && workspace.state != WorkspaceState::Closed
                })
                .map(|workspace| CloudWorkspace {
                    id: workspace.id.clone(),
                    role: workspace.role,
                })
        });
        if paid.is_some() && self.moving_up.paid != paid {
            self.moving_up.held = None;
        }
        self.moving_up.paid = paid;
        if self.moving_up.paid.is_none() {
            self.moving_up.held = None;
        }
        cx.notify();
    }

    /// Forgets what is known about a paid workspace.
    pub(crate) fn clear_paid(&mut self) {
        self.moving_up.paid = None;
        self.moving_up.held = None;
    }

    /// Whether there is anything of a business in the workspace on this computer.
    pub(crate) fn has_local_business(&self) -> bool {
        local_has_something(self)
    }

    /// What the app says about a plan this account already pays for, once the machine has
    /// said whether it holds a business and there is something on this computer.
    pub fn cloud_plan(&self) -> Option<CloudPlan> {
        if self.is_on_cloud() || !matches!(self.phase(), Phase::Open) {
            return None;
        }
        self.moving_up.paid.as_ref()?;
        let held = self.moving_up.held?;
        if !local_has_something(self) {
            return None;
        }
        Some(if held {
            CloudPlan::Moved
        } else {
            CloudPlan::NotMoved
        })
    }

    /// Goes to the Cloud workspace this account pays for.
    pub fn open_paid_cloud(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self
            .cloud
            .me_answer
            .as_ref()
            .and_then(|me| me.workspace.clone())
        else {
            return;
        };
        if workspace.role != Role::Admin || workspace.state == WorkspaceState::Closed {
            return;
        }
        self.go_to_cloud(workspace, cx);
    }

    /// Whether somebody is signed in to Blank on this computer.
    pub(crate) fn signed_in_on_this_computer(&self) -> bool {
        matches!(
            self.account,
            blank_protocol::AccountStanding::SignedIn { .. }
        )
    }
}
