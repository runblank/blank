//! Actions with a time: the timer that runs each of them once, and what the Scheduled page asks
//! for. Everything stands in the workspace, so after a restart it goes on where it stopped.

pub(crate) mod files;
pub(crate) mod tools;

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_core::{ItemState, Moment, TodayItem, why_not};
use blank_db::{
    Action, ActionAgreed, ActionEnd, ActionPart, ActionRow, Database, DecisionOutcome, DueAction,
    DueWork, Outcome, ProposalStatus, Stop,
};
use blank_protocol::{
    AskedWords, Decided, Decision, Failure, Method, Notice, Progress, Reschedule, ScheduledAction,
    ScheduledFound, ScheduledOf, ScheduledPart, ScheduledRow, ScheduledRows, ScheduledState, call,
    code,
};
use serde_json::Value;
use tokio::sync::{Notify, watch};

use crate::{
    calls::{decided, failed, open, reply},
    person::Person,
    shared::{Caller, Shared},
    whatsapp::library::today,
};

/// The longest time between two looks at the clock: the timers of a computer that sleeps stand
/// still.
const LOOKS_AT_LEAST: Duration = Duration::from_secs(20);

/// How often the files from before are looked through.
const TIDIES_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The shortest wait, for a time that is almost there.
const SOON: Duration = Duration::from_millis(10);

/// How long an answer waits for an action to begin or to stop. It goes on by itself after that.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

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

    /// Tells an action that runs to stop.
    fn stop(&self, id: i64) {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, stop)) = running.as_ref().filter(|(runs, _)| *runs == id) {
            stop.send_replace(true);
        }
    }
}

/// Runs every action once its time has come, as long as the server runs.
pub(crate) async fn work(shared: Arc<Shared>) {
    let mut watch = shared.workspace_watch();
    let mut tidied = None::<Instant>;
    let mut broke_off = false;
    loop {
        // While the business moves, nothing runs here.
        let open = shared.database().filter(|_| !shared.is_moving());
        if let Some(db) = &open
            && tidied.is_none_or(|tidied| tidied.elapsed() > TIDIES_EVERY)
        {
            tidied = Some(Instant::now());
            if let Err(error) = files::tidy(&shared, db).await {
                tracing::warn!(reason = %format!("{error:#}"), "the files from before were not looked through");
            }
        }
        let wait = match open {
            Some(db) => {
                let next = round(&shared, &db, broke_off).await;
                broke_off = next.is_err();
                next.unwrap_or_else(|error| {
                    tracing::warn!(reason = %format!("{error:#}"), "the actions with a time were not looked at");
                    LOOKS_AT_LEAST
                })
            }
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

/// Runs what is due, one after the other, and gives when to look again. When the round before
/// broke off, the action it ran may still be marked as running and is looked after first.
async fn round(shared: &Arc<Shared>, db: &Database, broke_off: bool) -> anyhow::Result<Duration> {
    if broke_off {
        let _one = shared.scheduled.one.lock().await;
        db.recover_actions().await?;
        shared.tell(Notice::Changed);
        shared.tell(Notice::Scheduled);
    }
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
    match due.work {
        // Others may have the file open.
        DueWork::File(_) => shared.tell(Notice::Changed),
        _ => tell(shared, &due.person, Notice::Changed),
    }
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
        if shared.on_machine() && db.hand_action_over(due).await? {
            tell(shared, "admin", Notice::Changed);
            tell(shared, "admin", Notice::Scheduled);
            return Ok(());
        }
        return db.let_go_of_action(due).await;
    };
    let db = person.database().context("the workspace of a person")?;
    match &due.work {
        DueWork::Changes => db.run_action_changes(due, stop).await.map(drop),
        DueWork::Function(function) => {
            let end = today::run_due(shared, &person, &db, due.id, function).await;
            db.action_ended(due, end).await.map(drop)
        }
        DueWork::File(file) => files::run_due(shared, &person, &db, due, file, stop).await,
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

/// A person says yes to a row. Nothing when the row has no time. One whose time has passed runs
/// at once, and the answer comes when it is over; any other waits, and the answer has its time.
pub(crate) async fn approve(
    shared: &Arc<Shared>,
    db: &Database,
    id: i64,
) -> anyhow::Result<Option<(DecisionOutcome, Option<i64>)>> {
    let mut moved = shared.scheduled.moved.subscribe();
    let (agreed, mut tell) = db.agree_to_action(id).await?;
    let at = match agreed {
        ActionAgreed::NoTime => return Ok(None),
        ActionAgreed::Decided => anyhow::bail!("row {id} on Today was decided before"),
        ActionAgreed::Waits(at) => Some(at),
        ActionAgreed::Due => None,
    };
    shared.scheduled.wake();
    self::tell(shared, db.person(), Notice::Scheduled);
    tell.push(db.person().to_string());
    let done = |outcome| DecisionOutcome { outcome, tell };
    if at.is_some() {
        return Ok(Some((done(Outcome::Done), at)));
    }
    loop {
        let action = db.action(id).await?;
        let action = action.context("the action went back to Today")?;
        match action.row.status {
            ProposalStatus::Approved => return Ok(Some((done(Outcome::Done), None))),
            ProposalStatus::Failed => {
                let why = why_not(action.error.as_deref().unwrap_or_default(), false);
                return Ok(Some((done(Outcome::Failed(why)), None)));
            }
            _ => moved.changed().await.context("the server stops")?,
        }
    }
}

/// Takes the yes to a row back that still waits for its time, or an edit to a file. Nothing
/// when the row is neither.
pub(crate) async fn undo(
    shared: &Arc<Shared>,
    person: Option<&Arc<Person>>,
    db: &Database,
    id: i64,
) -> anyhow::Result<Option<DecisionOutcome>> {
    if db.disagree_to_action(id).await? {
        shared.scheduled.wake();
        return Ok(Some(DecisionOutcome {
            outcome: Outcome::Done,
            tell: vec![db.person().to_string()],
        }));
    }
    match person {
        Some(person) => files::undo(shared, person, db, id).await,
        None => Ok(None),
    }
}

/// Why an action could not be taken back, as the page shows it.
pub(crate) async fn why_not_undone(db: &Database, id: i64) -> Option<String> {
    let action = db.action(id).await.ok().flatten()?;
    action.error.map(|why| why_not(&why, true))
}

/// Waits a short while until the action stands as it should.
async fn until(
    db: &Database,
    moved: &mut watch::Receiver<u64>,
    id: i64,
    stands: impl Fn(&ActionRow) -> bool,
) -> anyhow::Result<()> {
    let waits = async {
        while db
            .action(id)
            .await?
            .is_some_and(|found| !stands(&found.row))
        {
            moved.changed().await.context("the server stops")?;
        }
        Ok(())
    };
    tokio::time::timeout(ANSWERS_WITHIN, waits)
        .await
        .unwrap_or(Ok(()))
}

/// Lets an action run now, and answers once it has begun.
async fn run_now(shared: &Shared, db: &Database, id: i64) -> anyhow::Result<DecisionOutcome> {
    let mut moved = shared.scheduled.moved.subscribe();
    let outcome = db.run_action_now(id).await?;
    if outcome.outcome == Outcome::Done {
        shared.scheduled.wake();
        let begun = |row: &ActionRow| row.running || row.status != ProposalStatus::Scheduled;
        until(db, &mut moved, id, begun).await?;
    }
    Ok(outcome)
}

/// Stops an action that runs, and answers once it has ended. What can't be stopped any more
/// ends as it ends.
async fn stop(shared: &Shared, db: &Database, id: i64) -> anyhow::Result<DecisionOutcome> {
    let mut moved = shared.scheduled.moved.subscribe();
    let tell = vec![db.person().to_string()];
    let found = db.action(id).await?;
    let outcome = match found {
        None => Outcome::Failed(not_there(id)),
        Some(_) => {
            shared.scheduled.stop(id);
            until(db, &mut moved, id, |row| !row.running).await?;
            Outcome::Done
        }
    };
    Ok(DecisionOutcome { outcome, tell })
}

/// Moves an action to another time.
pub(crate) async fn reschedule(
    shared: &Shared,
    db: &Database,
    id: i64,
    at: i64,
) -> anyhow::Result<DecisionOutcome> {
    let outcome = db.move_action(id, at).await?;
    shared.scheduled.wake();
    Ok(outcome)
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
    shared: &Arc<Shared>,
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
                let action = action.map(|action| in_full(shared, action));
                Ok(ScheduledFound { action })
            })
            .await
        }
        call::Reschedule::NAME => {
            reply::<call::Reschedule, _, _>(params, |asked: Reschedule| async move {
                let moved = reschedule(shared, &db, asked.proposal, asked.at).await;
                let at = Some(asked.at);
                let moved = said(shared, "reschedule", asked.proposal, moved).await?;
                let at = at.filter(|_| moved.done);
                Ok(Decided { at, ..moved })
            })
            .await
        }
        call::RunNow::NAME => {
            reply::<call::RunNow, _, _>(params, |asked: Decision| async move {
                let runs = run_now(shared, &db, asked.proposal).await;
                said(shared, "run_now", asked.proposal, runs).await
            })
            .await
        }
        call::StopAction::NAME => {
            reply::<call::StopAction, _, _>(params, |asked: Decision| async move {
                let stopped = stop(shared, &db, asked.proposal).await;
                said(shared, "stop_action", asked.proposal, stopped).await
            })
            .await
        }
        call::PutBack::NAME => {
            reply::<call::PutBack, _, _>(params, |asked: Decision| async move {
                let back = db.put_action_back(asked.proposal).await;
                shared.scheduled.wake();
                said(shared, "put_back", asked.proposal, back).await
            })
            .await
        }
        _ => Err(Failure::new(
            code::UNKNOWN_METHOD,
            format!("There is no call named {method}."),
        )),
    }
}

/// Says how a change to an action went, and has the person's windows read it again.
async fn said(
    shared: &Shared,
    what: &'static str,
    id: i64,
    outcome: anyhow::Result<DecisionOutcome>,
) -> Result<Decided, Failure> {
    let people = match &outcome {
        Ok(outcome) => outcome.tell.clone(),
        Err(_) => Vec::new(),
    };
    let answer = decided(shared, what, id, outcome).await?;
    for login in people {
        tell(shared, &login, Notice::Scheduled);
    }
    Ok(answer)
}

/// What is said about a row this person doesn't have.
fn not_there(id: i64) -> String {
    format!("There is no row with number {id}.")
}

/// A row as the page shows it.
pub(crate) fn shown(row: ActionRow) -> ScheduledRow {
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
fn in_full(shared: &Shared, action: Action) -> ScheduledAction {
    let undo = action.undo && (!action.file || files::is_kept(shared, action.row.id));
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
        undo,
        asked: action.asked.map(|asked| AskedWords {
            words: asked.words,
            by: asked.by,
            at: asked.at,
        }),
        approved_at: action.agreed_at,
        row,
    }
}
