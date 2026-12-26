//! Moving a business on this computer up to Cloud and what Cloud says afterwards.

use std::time::Duration;

use gpui::{Context, Task};

use crate::store::Store;

/// How often the app asks what Cloud says about this account.
const ME_EVERY: Duration = Duration::from_secs(3);

/// What a store keeps about moving its business to Cloud and about the plan it pays for.
pub struct MovingUp {
    /// The timer that asks the Cloud service what this account has, while one is set.
    poll: Option<Task<()>>,
}

impl Default for MovingUp {
    fn default() -> Self {
        Self::new()
    }
}

impl MovingUp {
    /// Nothing known and nothing asked yet.
    pub fn new() -> Self {
        Self { poll: None }
    }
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

    /// Whether somebody is signed in to Blank on this computer.
    pub(crate) fn signed_in_on_this_computer(&self) -> bool {
        matches!(
            self.account,
            blank_protocol::AccountStanding::SignedIn { .. }
        )
    }
}
