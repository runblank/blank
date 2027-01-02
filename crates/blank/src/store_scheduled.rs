//! The scheduled actions as the store reads them, and what a person does with one.

use std::{future::Future, time::Duration};

use blank_protocol::{
    Decided, Decision, Nothing, Reschedule, ScheduledAction, ScheduledOf, ScheduledRows,
    call::{self, Method},
};
use gpui::{App, AppContext, Context, FutureExt, Task};

use crate::store::{Store, StoreEvent, log_decision};

/// How long an action that runs at once may keep Today from being read again.
const WAITS: Duration = Duration::from_secs(1);

/// The reading of Today that the news of an action asks for.
#[derive(Default)]
pub(crate) struct TodayReading {
    task: Option<Task<()>>,
    /// Whether there was more news meanwhile, so that it has to be read once more.
    stale: bool,
}

/// What a person does with an action that has a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionStep {
    /// Says yes to it: it waits for its time then, or runs at once when that has passed.
    Approve,
    /// Moves it to another time, in seconds since 1970.
    Move(i64),
    /// Runs it now, or once more.
    Run,
    Stop,
    Cancel,
    /// Takes a cancel back.
    PutBack,
    /// Takes back what it did, or its approval.
    Undo,
}

impl Store {
    /// Something about an action changed: the open page reads again, and so does Today,
    /// where one may have come back.
    pub(crate) fn scheduled_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(StoreEvent::Scheduled);
        self.read_today(cx);
    }

    /// Reads the rows of Today alone, once at a time. The news of a running action comes too
    /// often to read the whole workspace for it.
    fn read_today(&mut self, cx: &mut Context<Self>) {
        if self.today_reading.task.is_some() || self.is_busy() {
            self.today_reading.stale = true;
            return;
        }
        let Some(link) = self.open_link() else {
            return;
        };
        let asked = link.call::<call::Today>(Nothing {});
        self.today_reading.task = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| {
                store.today_reading.task = None;
                match result {
                    // What is under way may have changed it: it is read again after that.
                    _ if store.is_busy() => store.today_reading.stale = true,
                    Ok(rows) => store.take_today(rows, cx),
                    Err(_) => tracing::warn!("Today could not be read"),
                }
                store.read_today_if_stale(cx);
            })
            .ok();
        }));
    }

    /// Reads Today once more when there was news while something else was under way.
    pub(crate) fn read_today_if_stale(&mut self, cx: &mut Context<Self>) {
        if !self.is_busy() && std::mem::take(&mut self.today_reading.stale) {
            self.read_today(cx);
        }
    }

    /// Asks for some of the rows of one part. `None` while the workspace is not open.
    pub fn scheduled_rows(
        &self,
        asked: ScheduledOf,
        cx: &App,
    ) -> Option<Task<anyhow::Result<ScheduledRows>>> {
        self.ask_scheduled::<call::Scheduled>(asked, cx)
    }

    /// Asks for one action with all that is known of it. It answers `None` when the action is
    /// gone, such as one that was canceled.
    pub fn scheduled_action(
        &self,
        id: i64,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Option<ScheduledAction>>>> {
        let asked = self.ask_scheduled::<call::ScheduledAction>(Decision { proposal: id }, cx)?;
        Some(cx.background_spawn(async move { Ok(asked.await?.action) }))
    }

    fn ask_scheduled<M: Method>(
        &self,
        asked: M::Params,
        cx: &App,
    ) -> Option<Task<anyhow::Result<M::Answer>>> {
        let call = self.open_link()?.call::<M>(asked);
        Some(cx.background_spawn(call))
    }

    /// Does `step` with the action `id`, then reads the workspace again. `None` while the
    /// workspace is not open. The answer says whether it was done, or why it was refused.
    pub fn step_action(
        &mut self,
        id: i64,
        step: ActionStep,
        cx: &mut Context<Self>,
    ) -> Option<Task<anyhow::Result<Decided>>> {
        let link = self.open_link()?.clone();
        let asked = Decision { proposal: id };
        Some(match step {
            ActionStep::Move(at) => {
                let asked = Reschedule { proposal: id, at };
                self.write("reschedule", id, link.call::<call::Reschedule>(asked), cx)
            }
            ActionStep::Approve
                if self
                    .today()
                    .iter()
                    .any(|row| row.id == id && row.at.is_some()) =>
            {
                self.approve_action(id, link.call::<call::Approve>(asked), cx)
            }
            ActionStep::Approve => self.write("approve", id, link.call::<call::Approve>(asked), cx),
            ActionStep::Run => self.write("run now", id, link.call::<call::RunNow>(asked), cx),
            ActionStep::Stop => self.write("stop", id, link.call::<call::StopAction>(asked), cx),
            ActionStep::Cancel => self.write("cancel", id, link.call::<call::Withdraw>(asked), cx),
            ActionStep::PutBack => {
                self.write("put back", id, link.call::<call::PutBack>(asked), cx)
            }
            ActionStep::Undo => self.write("undo", id, link.call::<call::Undo>(asked), cx),
        })
    }

    /// Says yes to an action with a time. The answer about one that runs at once comes when it
    /// is over, which can take minutes. Nothing else is read for a moment only: after that
    /// Today shows that it isn't done yet.
    fn approve_action(
        &mut self,
        id: i64,
        asked: impl Future<Output = anyhow::Result<Decided>> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<anyhow::Result<Decided>> {
        let mut answer = cx.background_spawn(asked);
        let world = self.begin_write();
        cx.spawn(async move |this, cx| {
            let quick = (&mut answer).with_timeout(WAITS, cx.background_executor());
            let quick = quick.await;
            let read = |store: &mut Store, cx: &mut Context<Store>| store.end_write(world, cx);
            this.update(cx, read).ok();
            let result = match quick {
                Ok(result) => result,
                Err(_) => {
                    let result = answer.await;
                    this.update(cx, |store, cx| store.read(cx)).ok();
                    result
                }
            };
            log_decision("approve", id, &result);
            result
        })
    }
}
