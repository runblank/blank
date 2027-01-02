//! Actions with a time: the timer that runs each of them once, and what the Scheduled page asks
//! for. Everything stands in the workspace, so after a restart it goes on where it stopped.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use anyhow::Context;
use blank_core::{ItemState, Moment, TodayItem, why_not};
use blank_db::{
    Action, ActionEnd, ActionPart, ActionRow, Database, DueAction, DueWork, ProposalStatus, Stop,
};
use blank_protocol::{
    AskedWords, Decided, Decision, Failure, Method, Notice, Progress, Reschedule, ScheduledAction,
    ScheduledFound, ScheduledOf, ScheduledPart, ScheduledRow, ScheduledRows, ScheduledState, call,
    code,
};
use serde_json::Value;
use tokio::sync::{Notify, watch};

use crate::{
    calls::{failed, open, reply},
    person::Person,
    shared::{Caller, Shared},
    whatsapp::library::today,
};

/// The longest time between two looks at the clock: the timers of a computer that sleeps stand
/// still.
const LOOKS_AT_LEAST: Duration = Duration::from_secs(20);

/// The shortest wait, for a time that is almost there.
const SOON: Duration = Duration::from_millis(10);

/// What the server keeps of the actions with a time.
#[derive(Default)]
pub(crate) struct Scheduler {
    /// Something changed that the timer may wait for.
    woken: Notify,
    /// Held while an action runs, so that one runs after the other.
    one: tokio::sync::Mutex<()>,
    /// The action that runs, and where it is told to stop.
    running: Mutex<Option<(i64, watch::Sender<bool>)>>,
    /// Counts on whenever an action began or ended.
    moved: watch::Sender<u64>,
}

impl Scheduler {
    /// Has the timer look again.
    pub(crate) fn wake(&self) {
        self.woken.notify_one();
    }

    /// Waits until no action runs. While the business moves none begins after that.
    pub(crate) async fn rests(&self) {
        drop(self.one.lock().await);
    }

    fn now_runs(&self, running: Option<(i64, watch::Sender<bool>)>) {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = running;
        self.moved.send_modify(|moved| *moved += 1);
    }
}

/// Runs every action once its time has come, as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    loop {
        // While the business moves, nothing runs here.
        let wait = match shared.database().filter(|_| !shared.is_moving()) {
            Some(db) => round(&shared, &db).await.unwrap_or_else(|error| {
                tracing::warn!(reason = %format!("{error:#}"), "the actions with a time were not looked at");
                LOOKS_AT_LEAST
            }),
            None => LOOKS_AT_LEAST,
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = shared.scheduled.woken.notified() => {}
            changed = watch.changed() => if changed.is_err() {
                return;
            },
        }
    }
}

/// Runs what is due, one after the other, and gives when to look again.
async fn round(shared: &Arc<Shared>, db: &Database) -> anyhow::Result<Duration> {
    loop {
        let _one = shared.scheduled.one.lock().await;
        if shared.is_moving() {
            return Ok(LOOKS_AT_LEAST);
        }
        let Some(due) = db.take_due_action().await? else {
            break;
        };
        run(shared, db, due).await?;
    }
    let next = db.next_action().await?;
    let next = next.map(|seconds| Duration::from_secs_f64(seconds.clamp(0.0, 1e6)));
    Ok(next.unwrap_or(LOOKS_AT_LEAST).clamp(SOON, LOOKS_AT_LEAST))
}

/// Runs one action and keeps how it went.
async fn run(shared: &Arc<Shared>, db: &Database, due: DueAction) -> anyhow::Result<()> {
    let (stop, asked) = watch::channel(false);
    shared.scheduled.now_runs(Some((due.id, stop)));
    tell(shared, &due.person, Notice::Scheduled);
    let went = match carry_out(shared, db, &due, asked).await {
        Ok(()) => Ok(()),
        // Whatever broke, the row never stands there as running for good.
        Err(error) => {
            tracing::error!(id = due.id, reason = %format!("{error:#}"), "an action with a time broke off");
            let why = format!("{error:#}");
            let end = ActionEnd::Failed { why, again: true };
            db.action_ended(&due, end).await.map(drop)
        }
    };
    shared.recheck_people().await;
    shared.scheduled.now_runs(None);
    tell(shared, &due.person, Notice::Changed);
    tell(shared, &due.person, Notice::Scheduled);
    went
}

/// Does what approving the row does, as the same person, with the rights they have now.
async fn carry_out(
    shared: &Arc<Shared>,
    db: &Database,
    due: &DueAction,
    stop: Stop,
) -> anyhow::Result<()> {
    let Some(person) = person_of(shared, db, &due.person).await? else {
        return db.let_go_of_action(due).await;
    };
    let db = person.database().context("the workspace of a person")?;
    match &due.work {
        DueWork::Changes => db.run_action_changes(due, stop).await.map(drop),
        DueWork::Function(function) => {
            let end = today::run_due(shared, &person, &db, due.id, function).await;
            db.action_ended(due, end).await.map(drop)
        }
    }
}

/// The person an action runs as, when they still work here.
async fn person_of(
    shared: &Arc<Shared>,
    db: &Database,
    login: &str,
) -> anyhow::Result<Option<Arc<Person>>> {
    if shared.on_machine() {
        let standings = db.standings(&[login.to_string()]).await?;
        if !standings.first().is_some_and(|person| person.can_login) {
            return Ok(None);
        }
    }
    let person = shared.person_for(login, None, None).await?;
    Ok((person.login() == login).then_some(person))
}

/// Tells one person's windows something.
pub(crate) fn tell(shared: &Shared, login: &str, notice: Notice) {
    let live = shared.live_people();
    if let Some(person) = live.iter().find(|person| person.login() == login) {
        person.tell(notice);
    }
}

/// Whether this is a call about actions with a time.
pub(crate) fn is_call(method: &str) -> bool {
    [call::Scheduled::NAME, call::ScheduledAction::NAME].contains(&method) || changes(method)
}

/// Whether this call changes what happens, and when.
pub(crate) fn changes(method: &str) -> bool {
    [
        call::Reschedule::NAME,
        call::RunNow::NAME,
        call::StopAction::NAME,
        call::PutBack::NAME,
    ]
    .contains(&method)
}

/// Answers one call about actions with a time, as the person who asks.
pub(crate) async fn answer(
    _shared: &Arc<Shared>,
    caller: Caller,
    method: &str,
    params: Value,
) -> Result<Value, Failure> {
    let db = open(&caller)?;
    match method {
        call::Scheduled::NAME => {
            reply::<call::Scheduled, _, _>(params, |of: ScheduledOf| async move {
                let after = of.after.map(|after| (after.at, after.id));
                let part = match of.part {
                    ScheduledPart::Running => ActionPart::Running,
                    ScheduledPart::Scheduled => ActionPart::Scheduled,
                    ScheduledPart::Completed => ActionPart::Over,
                };
                let read = db.actions(part, of.find, after, of.limit).await;
                let (rows, count) = read.map_err(failed)?;
                let rows = rows.into_iter().map(shown).collect();
                Ok(ScheduledRows { rows, count })
            })
            .await
        }
        call::ScheduledAction::NAME => {
            reply::<call::ScheduledAction, _, _>(params, |asked: Decision| async move {
                let action = db.action(asked.proposal).await.map_err(failed)?;
                let action = action.map(in_full);
                Ok(ScheduledFound { action })
            })
            .await
        }
        call::Reschedule::NAME => {
            reply::<call::Reschedule, _, _>(params, |asked: Reschedule| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        call::RunNow::NAME => {
            reply::<call::RunNow, _, _>(params, |asked: Decision| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        call::StopAction::NAME => {
            reply::<call::StopAction, _, _>(params, |asked: Decision| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        call::PutBack::NAME => {
            reply::<call::PutBack, _, _>(params, |asked: Decision| async move {
                Ok(not_there(asked.proposal))
            })
            .await
        }
        _ => Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        )),
    }
}

/// The answer about a row this person doesn't have.
fn not_there(id: i64) -> Decided {
    Decided {
        done: false,
        refusal: Some(format!("There is no row with number {id}.")),
        at: None,
    }
}

/// A row as the page shows it.
fn shown(row: ActionRow) -> ScheduledRow {
    let state = match row.status {
        _ if row.running => ScheduledState::Running,
        ProposalStatus::Failed => ScheduledState::Failed,
        ProposalStatus::Approved => ScheduledState::Completed,
        _ => ScheduledState::Scheduled,
    };
    let progress = row.progress.as_deref();
    ScheduledRow {
        id: row.id,
        name: row.name,
        state,
        at: row.at,
        late: row.late,
        progress: progress.and_then(|progress| serde_json::from_str::<Progress>(progress).ok()),
    }
}

/// An action with everything the page shows when it is open.
fn in_full(action: Action) -> ScheduledAction {
    let row = shown(action.row);
    let moment = Moment {
        clock: String::new(),
        day: String::new(),
        today: false,
        seconds_ago: 0,
    };
    let card = TodayItem::from_card(
        row.id,
        ItemState::Approved,
        &action.card,
        &moment,
        None,
        None,
    );
    let taking_back = row.state != ScheduledState::Failed;
    ScheduledAction {
        plan: card.plan,
        proof: card.proof,
        why: action.error.map(|why| why_not(&why, taking_back)),
        again: action.again,
        undo: action.undo,
        asked: action.asked.map(|asked| AskedWords {
            words: asked.words,
            by: asked.by,
            at: asked.at,
        }),
        approved_at: action.agreed_at,
        row,
    }
}
