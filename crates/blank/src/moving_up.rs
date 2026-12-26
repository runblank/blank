//! Moving a business on this computer up to Cloud and what Cloud says afterwards.

use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use blank_client::{
    CloudError, CloudPasses, Line, PersonState, Role, Service, Update, Waits, Workspace,
    WorkspaceState,
    web::{Ask, Machine, Method, SendFile, WebError},
};
use blank_core::{Json, JsonMap};
use blank_protocol::{Nothing, TeamAsk, call};
use blank_ui::ToastTone;
use gpui::{AppContext as _, AsyncApp, Context, Entity, EntityId, Task, WeakEntity, Window};

use crate::app::BlankWindow;
use crate::cloud::CloudWorkspace;
use crate::moving::{MovingFailure, MovingState, MovingStep};
use crate::plan::CloudPlan;
use crate::store::{Phase, Store};

/// How often the app asks what Cloud says while the upgrade page waits for payment.
const PAY_EVERY: Duration = Duration::from_secs(3);

/// How long an upgrade page may wait for a payment before Blank stops asking.
const PAY_WAIT: Duration = Duration::from_secs(60 * 60);

/// How often the app asks after a cancelled payment, in case it arrives after all.
const CANCEL_EVERY: Duration = Duration::from_secs(60);

/// How long the app asks after a cancelled payment.
const CANCEL_WAIT: Duration = Duration::from_secs(15 * 60);

/// How long the first wait is after a machine could not say what it holds.
const PROBE_FIRST: Duration = Duration::from_secs(5);

/// The longest wait between tries at a machine that does not answer.
const PROBE_MOST: Duration = Duration::from_secs(60);

/// How long one try at a machine may take.
const PROBE_ATTEMPT: Duration = Duration::from_secs(10);

/// The least time between two checks of a machine that already answered.
const PROBE_AGAIN: Duration = Duration::from_secs(5 * 60);

/// How long the app waits for a machine to be ready to receive a business.
const SERVER_WAIT: Duration = Duration::from_secs(15 * 60);

/// How long a part may go without a new byte reaching the machine.
const COPY_STALL: Duration = Duration::from_secs(120);

/// How long the machine may go without answering while it starts anew.
const RESTART_WAIT: Duration = Duration::from_secs(3 * 60);

/// A move of this computer's business to Cloud, as the windows see it.
#[derive(Clone, Debug)]
pub struct MoveRun {
    /// Which move this is, so news from an earlier one is ignored.
    pub serial: u64,
    /// The Cloud workspace it moves to.
    pub workspace: CloudWorkspace,
    /// How far the move has come.
    pub state: MovingState,
    /// Whether the moving screen is shown yet.
    pub screen: bool,
    /// Whether it still waits for the open files to be saved.
    pub preparing: bool,
}

/// The end of a move, kept for the windows to close the moving screen once.
pub struct MoveFinished {
    /// Which move ended.
    pub serial: u64,
    /// Whether the business is on Cloud now.
    pub success: bool,
}

/// What the windows told the store about saving their open files before a move.
struct Prepare {
    serial: u64,
    /// The windows that answered for this move.
    known: HashSet<EntityId>,
    /// The windows whose open file is still being saved.
    saving: HashSet<EntityId>,
    /// Whether one of them could not save its file.
    failed: bool,
}

/// Where a move of the business to Cloud has got to, kept across a try again.
#[derive(Clone, Debug)]
pub struct MoveProgress {
    /// The Cloud workspace it moves to.
    pub workspace: CloudWorkspace,
    /// The copy of the business on this computer, once packed.
    pub packed: Option<blank_protocol::Packed>,
    /// The move on the machine, once it began.
    pub move_id: Option<String>,
    /// How many bytes one part of the copy is.
    pub part_bytes: u64,
    /// How many bytes of the copy the machine has.
    pub have: u64,
    /// Whether the machine was asked to unpack what arrived.
    pub open_asked: bool,
    /// Whether this try already went back to copy the data after the machine lost the move.
    pub redid_copy: bool,
}

impl MoveProgress {
    fn new(workspace: CloudWorkspace) -> MoveProgress {
        MoveProgress {
            workspace,
            packed: None,
            move_id: None,
            part_bytes: 0,
            have: 0,
            open_asked: false,
            redid_copy: false,
        }
    }
}

/// How long the app asks the Cloud service for `me` after the upgrade page stops waiting.
enum PaymentPoll {
    /// The upgrade page waits for the payment in the browser.
    Waiting { started: Instant },
    /// The person cancelled the wait or closed the page, so a payment may still arrive.
    AfterCancel { started: Instant },
}

/// What a store keeps about moving its business to Cloud and about the plan it pays for.
pub struct MovingUp {
    /// Whether and how long the app asks the Cloud service what this account has.
    payment: Option<PaymentPoll>,
    /// The timer that asks, while one is set.
    poll: Option<Task<()>>,
    /// The workspace of which this account is the owner and that is not closed, when
    /// `me` named one and the business is still here on this computer.
    paid: Option<CloudWorkspace>,
    /// Whether that workspace's machine holds a business already, once known.
    held: Option<bool>,
    /// Counts checks of what the machine holds, so an older one is ignored.
    probe_serial: u64,
    /// The check of what the machine holds that is under way.
    probe: Option<Task<()>>,
    /// When the machine was last asked what it holds.
    probe_last: Option<Instant>,
    /// The move under way, if one is.
    run: Option<MoveRun>,
    /// How the last move ended, for the windows to close its screen.
    finished: Option<MoveFinished>,
    /// What the windows have answered about saving their open files.
    prepare: Option<Prepare>,
    /// Counts moves started, so news from an earlier one is ignored.
    serial: u64,
    /// Where the move under way has got to.
    progress: Option<MoveProgress>,
    /// The task carrying out the move under way.
    task: Option<Task<()>>,
    /// Whether going back from the move is under way.
    leaving: bool,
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
            payment: None,
            poll: None,
            paid: None,
            held: None,
            probe_serial: 0,
            probe: None,
            probe_last: None,
            run: None,
            finished: None,
            prepare: None,
            serial: 0,
            progress: None,
            task: None,
            leaving: false,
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

/// Puts a store's move on the window that observes it: saves an open file first, shows
/// the moving screen while one runs, and closes it with the toast once the business is on
/// Cloud.
pub fn sync_window(
    view: &mut BlankWindow,
    store: &Entity<Store>,
    window: &mut Window,
    cx: &mut Context<BlankWindow>,
) {
    let (preparing, screen, finished) = {
        let store = store.read(cx);
        let moving = &store.moving_up;
        let preparing = moving.prepare.as_ref().map(|prepare| prepare.serial);
        let screen = moving
            .run
            .as_ref()
            .filter(|run| run.screen && !run.preparing)
            .map(|run| run.state.clone());
        let finished = moving
            .finished
            .as_ref()
            .map(|finished| (finished.serial, finished.success));
        (preparing, screen, finished)
    };
    if let Some(serial) = preparing
        && view.move_checked != serial
    {
        view.move_checked = serial;
        let dirty = view.file().is_some_and(|file| {
            let file = file.read(cx);
            file.is_open() && file.needs_save()
        });
        if dirty && let Some(file) = view.file() {
            file.update(cx, |file, cx| file.save_now(cx));
        }
        let store = store.clone();
        cx.defer_in(window, move |_this, _window, cx| {
            let id = cx.entity().entity_id();
            store.update(cx, |store, cx| store.prepare_window(serial, id, dirty, cx));
        });
    }
    if let Some(state) = screen {
        if !view.has_moving() {
            view.show_moving(cx);
        }
        view.show_moving_state(state, cx);
    } else if let Some((_serial, success)) = finished
        && view.has_moving()
    {
        view.close_moving(cx);
        if success {
            view.show_toast("Your business is on Cloud.", ToastTone::Good, None, cx);
        }
    }
}

impl Store {
    /// Starts moving this computer's business to the Cloud workspace its owner pays for.
    /// Does nothing when a move is under way already or while a copy opens here.
    pub fn start_move(&mut self, cx: &mut Context<Self>) {
        if self.moving_up.run.is_some() || self.opens_copy() {
            return;
        }
        let Some(workspace) = self.moving_up.paid.clone() else {
            return;
        };
        self.moving_up.probe_serial += 1;
        self.moving_up.probe = None;
        self.moving_up.task = None;
        self.moving_up.leaving = false;
        self.moving_up.serial += 1;
        let serial = self.moving_up.serial;
        self.moving_up.finished = None;
        self.moving_up.prepare = Some(Prepare {
            serial,
            known: HashSet::new(),
            saving: HashSet::new(),
            failed: false,
        });
        self.moving_up.progress = Some(MoveProgress::new(workspace.clone()));
        self.moving_up.run = Some(MoveRun {
            serial,
            workspace,
            state: MovingState::new(),
            screen: false,
            preparing: true,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            loop {
                let end = this
                    .update(cx, |store, cx| {
                        if store
                            .moving_up
                            .run
                            .as_ref()
                            .is_none_or(|run| run.serial != serial)
                        {
                            return true;
                        }
                        let Some(prepare) = &store.moving_up.prepare else {
                            return true;
                        };
                        if prepare.failed {
                            tracing::info!(
                                "a move did not begin because an open file could not be saved"
                            );
                            store.moving_up.run = None;
                            store.moving_up.prepare = None;
                            store.moving_up.progress = None;
                            cx.notify();
                            return true;
                        }
                        if !prepare.saving.is_empty() {
                            return false;
                        }
                        if let Some(run) = &mut store.moving_up.run {
                            run.preparing = false;
                            run.screen = true;
                        }
                        tracing::info!("a move to Cloud begins");
                        store.moving_up.prepare = None;
                        let task = cx.spawn(async move |this, cx| {
                            drive_move(this, cx, serial).await;
                        });
                        store.moving_up.task = Some(task);
                        cx.notify();
                        true
                    })
                    .unwrap_or(true);
                if end {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        })
        .detach();
    }

    /// Notes what the window `id` answered about the file it has open before this move.
    pub(crate) fn prepare_window(
        &mut self,
        serial: u64,
        id: EntityId,
        saving: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(prepare) = &mut self.moving_up.prepare else {
            return;
        };
        if prepare.serial != serial || !prepare.known.insert(id) {
            return;
        }
        if saving {
            prepare.saving.insert(id);
        }
        cx.notify();
    }

    /// Whether the window `id` waits for its open file to save before a move.
    pub(crate) fn move_save_pending(&self, id: EntityId) -> bool {
        self.moving_up
            .prepare
            .as_ref()
            .is_some_and(|prepare| prepare.saving.contains(&id))
    }

    /// Takes the answer to saving the open file of window `id` before a move.
    pub(crate) fn prepare_save_done(&mut self, id: EntityId, saved: bool, cx: &mut Context<Self>) {
        let Some(prepare) = &mut self.moving_up.prepare else {
            return;
        };
        if !prepare.saving.remove(&id) {
            return;
        }
        if !saved {
            prepare.failed = true;
        }
        cx.notify();
    }
}

impl Store {
    /// Starts asking whether the payment arrived, every few seconds while the upgrade page
    /// waits, once a minute for a while after the person cancelled, and never otherwise.
    pub fn begin_payment_wait(&mut self, cx: &mut Context<Self>) {
        self.moving_up.payment = Some(PaymentPoll::Waiting {
            started: Instant::now(),
        });
        self.schedule_payment_poll(cx);
    }

    /// Stops asking every few seconds because the person cancelled or closed the page, and
    /// asks once a minute for a while in case the payment arrives after all.
    pub fn cancel_payment_wait(&mut self, cx: &mut Context<Self>) {
        if matches!(self.moving_up.payment, Some(PaymentPoll::Waiting { .. })) {
            self.moving_up.payment = Some(PaymentPoll::AfterCancel {
                started: Instant::now(),
            });
            self.schedule_payment_poll(cx);
        }
    }

    /// Stops asking for a payment because paying did not get through.
    pub fn fail_payment_wait(&mut self, cx: &mut Context<Self>) {
        if matches!(self.moving_up.payment, Some(PaymentPoll::Waiting { .. })) {
            self.moving_up.payment = None;
            self.moving_up.poll = None;
            cx.notify();
        }
    }

    /// Starts the next timer for `me`, when one is due.
    pub(crate) fn schedule_payment_poll(&mut self, cx: &mut Context<Self>) {
        self.moving_up.poll = None;
        let delay = match self.moving_up.payment {
            Some(PaymentPoll::Waiting { started }) => {
                if started.elapsed() >= PAY_WAIT {
                    self.moving_up.payment = None;
                    return;
                }
                PAY_EVERY
            }
            Some(PaymentPoll::AfterCancel { started }) => {
                if started.elapsed() >= CANCEL_WAIT {
                    self.moving_up.payment = None;
                    return;
                }
                CANCEL_EVERY
            }
            None => return,
        };
        self.moving_up.poll = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |store, cx| {
                let due = match store.moving_up.payment {
                    Some(PaymentPoll::Waiting { started }) => started.elapsed() < PAY_WAIT,
                    Some(PaymentPoll::AfterCancel { started }) => started.elapsed() < CANCEL_WAIT,
                    None => false,
                };
                if !due || store.is_on_cloud() || !store.signed_in_on_this_computer() {
                    store.moving_up.payment = None;
                    store.moving_up.poll = None;
                    return;
                }
                store.ask_me(cx);
                if !store.cloud.asking_me {
                    store.schedule_payment_poll(cx);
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
        let was_waiting = matches!(self.moving_up.payment, Some(PaymentPoll::Waiting { .. }));
        match paid {
            Some(workspace) => {
                self.moving_up.payment = None;
                self.moving_up.poll = None;
                let changed = self.moving_up.paid.as_ref() != Some(&workspace);
                if changed {
                    self.moving_up.paid = Some(workspace.clone());
                    self.moving_up.held = None;
                    self.start_probe(workspace, cx);
                } else if self.moving_up.run.is_none()
                    && self.moving_up.probe.is_none()
                    && self
                        .moving_up
                        .probe_last
                        .is_none_or(|at| at.elapsed() >= PROBE_AGAIN)
                {
                    self.start_probe(workspace, cx);
                }
                if was_waiting && self.moving_up.run.is_none() {
                    self.start_move(cx);
                }
            }
            None => {
                self.moving_up.paid = None;
                self.moving_up.held = None;
                self.moving_up.probe_serial += 1;
                self.moving_up.probe = None;
                self.moving_up.probe_last = None;
            }
        }
        cx.notify();
    }

    /// Starts checking what `workspace`'s machine holds, over a line of its own that is
    /// closed again once the answer is in.
    fn start_probe(&mut self, workspace: CloudWorkspace, cx: &mut Context<Self>) {
        self.moving_up.probe_serial += 1;
        let serial = self.moving_up.probe_serial;
        self.moving_up.probe_last = Some(Instant::now());
        let config = self.sign_in_service();
        let kept = self.load_kept();
        let cloud = self.cloud.service.clone();
        let id = workspace.id.clone();
        self.moving_up.probe = Some(cx.spawn(async move |this, cx| {
            let mut wait = PROBE_FIRST;
            loop {
                let current = this
                    .update(cx, |store, _| {
                        store.moving_up.probe_serial == serial
                            && store.moving_up.run.is_none()
                            && store.moving_up.paid.as_ref().map(|paid| paid.id.as_str())
                                == Some(id.as_str())
                    })
                    .unwrap_or(false);
                if !current {
                    return;
                }
                let service = Service::new(config.issuer.clone(), config.client.clone());
                let passes = CloudPasses::new(id.clone(), kept.clone(), service, cloud.clone());
                let deadline = Instant::now() + PROBE_ATTEMPT;
                match open_and_holds(passes, deadline, cx).await {
                    Ok(holds) => {
                        this.update(cx, |store, cx| {
                            if store.moving_up.probe_serial != serial
                                || store.moving_up.paid.as_ref().map(|paid| paid.id.as_str())
                                    != Some(id.as_str())
                            {
                                return;
                            }
                            let changed = store.moving_up.held != Some(holds);
                            store.moving_up.held = Some(holds);
                            if changed {
                                cx.notify();
                            }
                        })
                        .ok();
                        return;
                    }
                    Err(_) => {
                        cx.background_executor().timer(wait).await;
                        wait = (wait * 2).min(PROBE_MOST);
                    }
                }
            }
        }));
    }

    /// Forgets what is known about a paid workspace.
    pub(crate) fn clear_paid(&mut self) {
        self.moving_up.payment = None;
        self.moving_up.poll = None;
        self.moving_up.paid = None;
        self.moving_up.held = None;
        self.moving_up.probe_serial += 1;
        self.moving_up.probe = None;
        self.moving_up.probe_last = None;
    }

    /// Whether there is anything of a business in the workspace on this computer.
    pub(crate) fn has_local_business(&self) -> bool {
        local_has_something(self)
    }

    /// Whether this account pays for a Cloud workspace of its own.
    pub fn pays_cloud(&self) -> bool {
        self.moving_up.paid.is_some()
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

impl Store {
    /// Leaves the moving screen when the machine already holds a business.
    pub(crate) fn abort_move_not_empty(&mut self, serial: u64, cx: &mut Context<Self>) {
        if self
            .moving_up
            .run
            .as_ref()
            .is_none_or(|run| run.serial != serial)
        {
            return;
        }
        self.moving_up.held = Some(true);
        self.give_up_move(cx);
    }

    /// Whether a move is under way or failed and waiting for a choice.
    pub fn has_move_run(&self) -> bool {
        self.moving_up.run.is_some()
    }

    /// Goes on from the step the failed move stopped at, without copying what is there.
    pub fn retry_move(&mut self, cx: &mut Context<Self>) {
        if self.moving_up.leaving {
            return;
        }
        let Some(run) = &mut self.moving_up.run else {
            return;
        };
        if run.state.failure.is_none() {
            return;
        }
        let serial = run.serial;
        run.state.retry();
        if let Some(progress) = &mut self.moving_up.progress {
            progress.redid_copy = false;
        }
        self.moving_up.finished = None;
        self.moving_up.task = None;
        let task = cx.spawn(async move |this, cx| {
            drive_move(this, cx, serial).await;
        });
        self.moving_up.task = Some(task);
        cx.notify();
    }

    /// Stops the move, lets the business on this computer work again and leaves the
    /// moving screen as [`Store::finish_move`] does.
    pub fn give_up_move(&mut self, cx: &mut Context<Self>) {
        if self.moving_up.leaving {
            return;
        }
        let Some(run) = &self.moving_up.run else {
            return;
        };
        let serial = run.serial;
        let link = self.link.clone();
        let copy = self
            .moving_up
            .progress
            .as_ref()
            .and_then(|progress| progress.packed.as_ref())
            .map(|packed| packed.path.clone());
        self.moving_up.leaving = true;
        self.moving_up.task = None;
        cx.spawn(async move |this, cx| {
            if let Some(link) = link {
                let _ = link.call::<call::CarryOn>(Nothing {}).await;
            }
            if let Some(path) = copy {
                let _ = std::fs::remove_file(path);
            }
            this.update(cx, |store, cx| {
                store.moving_up.leaving = false;
                store.finish_move(serial, false, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// Where a step of the move leaves the move.
enum StepEnd {
    /// Go on to this step.
    Next(MovingStep),
    /// The machine holds a business already.
    NotEmpty,
}

/// Carries a move on from the step its screen shows, until it ends.
async fn drive_move(this: WeakEntity<Store>, cx: &mut AsyncApp, serial: u64) {
    loop {
        let step = match this.update(cx, |store, _| {
            let run = store.moving_up.run.as_ref()?;
            (run.serial == serial).then_some(run.state.step)
        }) {
            Ok(Some(step)) => step,
            _ => return,
        };
        tracing::info!(?step, "a step of the move begins");
        let result = match step {
            MovingStep::CheckingPayment => step_checking_payment(&this, cx, serial).await,
            MovingStep::StartingServer => step_starting_server(&this, cx, serial).await,
            MovingStep::CopyingData => step_copying_data(&this, cx, serial).await,
            MovingStep::CopyingFiles => step_copying_files(&this, cx, serial).await,
            MovingStep::Checking => step_checking(&this, cx, serial).await,
            MovingStep::Opening => step_opening(&this, cx, serial).await,
        };
        if let Err(failure) = &result {
            tracing::info!(?failure, ?step, "a step of the move stopped");
        }
        match result {
            Ok(StepEnd::NotEmpty) => {
                this.update(cx, |store, cx| store.abort_move_not_empty(serial, cx))
                    .ok();
                return;
            }
            Ok(StepEnd::Next(next)) => {
                let moved = this
                    .update(cx, |store, cx| {
                        let Some(run) = store
                            .moving_up
                            .run
                            .as_mut()
                            .filter(|run| run.serial == serial)
                        else {
                            return false;
                        };
                        run.state.set_step(next);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !moved {
                    return;
                }
            }
            Err(failure) => {
                this.update(cx, |store, cx| {
                    if let Some(run) = store
                        .moving_up
                        .run
                        .as_mut()
                        .filter(|run| run.serial == serial)
                    {
                        run.state.fail(failure);
                        cx.notify();
                    }
                })
                .ok();
                return;
            }
        }
    }
}

/// Checks that `me` names the workspace this move goes to.
async fn step_checking_payment(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<StepEnd, MovingFailure> {
    let (config, kept, cloud, id) = this
        .update(cx, |store, _| {
            let run = store.moving_up.run.as_ref()?;
            if run.serial != serial {
                return None;
            }
            let config = store.sign_in_service();
            Some((
                config,
                store.load_kept(),
                store.cloud.service.clone(),
                run.workspace.id.clone(),
            ))
        })
        .ok()
        .flatten()
        .ok_or(MovingFailure::Other)?;
    let result = cx
        .background_spawn(async move {
            let service = Service::new(config.issuer, config.client);
            blank_client::block_on(async move { cloud.me_kept(&kept, &service).await })
        })
        .await;
    match result {
        Ok(me) => match me.workspace {
            Some(workspace)
                if workspace.role == Role::Admin
                    && workspace.state != WorkspaceState::Closed
                    && workspace.id == id =>
            {
                Ok(StepEnd::Next(MovingStep::StartingServer))
            }
            _ => Err(MovingFailure::Other),
        },
        Err(CloudError::Unreachable) => Err(MovingFailure::Internet),
        Err(_) => Err(MovingFailure::Other),
    }
}

async fn step_starting_server(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<StepEnd, MovingFailure> {
    let (config, kept, cloud, id) = this
        .update(cx, |store, _| {
            let run = store.moving_up.run.as_ref()?;
            if run.serial != serial {
                return None;
            }
            let config = store.sign_in_service();
            Some((
                config,
                store.load_kept(),
                store.cloud.service.clone(),
                run.workspace.id.clone(),
            ))
        })
        .ok()
        .flatten()
        .ok_or(MovingFailure::Other)?;
    let deadline = Instant::now() + SERVER_WAIT;
    loop {
        let config = config.clone();
        let kept = kept.clone();
        let cloud = cloud.clone();
        let id = id.clone();
        let result = cx
            .background_spawn(async move {
                let service = Service::new(config.issuer, config.client);
                blank_client::block_on(async move { cloud.pass_kept(&kept, &service, &id).await })
            })
            .await;
        match result {
            Ok(_) => break,
            Err(CloudError::Starting { retry_after } | CloudError::SlowDown { retry_after }) => {
                let now = Instant::now();
                if now >= deadline {
                    return Err(MovingFailure::Slow);
                }
                let wait = Duration::from_secs(retry_after.max(1)).min(deadline - now);
                cx.background_executor().timer(wait).await;
            }
            Err(CloudError::Unreachable) => return Err(MovingFailure::Internet),
            Err(_) => return Err(MovingFailure::Other),
        }
    }
    let service = Service::new(config.issuer, config.client);
    let passes = CloudPasses::new(id, kept, service, cloud);
    let holds = open_and_holds(passes, deadline, cx).await?;
    if holds {
        Ok(StepEnd::NotEmpty)
    } else {
        Ok(StepEnd::Next(MovingStep::CopyingData))
    }
}

async fn open_and_holds(
    passes: CloudPasses,
    deadline: Instant,
    cx: &mut AsyncApp,
) -> Result<bool, MovingFailure> {
    let (line, mut updates) =
        Line::start(passes, Waits::default()).map_err(|_| MovingFailure::Other)?;
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("blank-holds".to_string())
        .spawn(move || {
            let outcome = blank_client::block_on(async move {
                loop {
                    match updates.recv().await {
                        Some(Update::Open { connection, .. }) => {
                            return match connection.call::<call::Holds>(Nothing {}).await {
                                Ok(state) => Ok(state.holds),
                                Err(_) => Err(MovingFailure::Other),
                            };
                        }
                        Some(Update::Over(_)) | None => return Err(MovingFailure::Other),
                        Some(Update::Trying { .. } | Update::Lost) => {}
                    }
                }
            });
            let _ = said.send(outcome);
        })
        .map_err(|_| MovingFailure::Other)?;
    let outcome = loop {
        match heard.try_recv() {
            Ok(outcome) => break outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                break Err(MovingFailure::Other);
            }
        }
        if Instant::now() >= deadline {
            break Err(MovingFailure::Slow);
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    };
    drop(line);
    outcome
}

enum MoveAnswer {
    Ready(String, u64, u64),
    Have(u64),
    NotEmpty,
    Full,
    Retry,
    Other,
}
fn web_kind(error: WebError) -> MoveAnswer {
    match error {
        WebError::Refused { status, code } if status == 507 || code == "full" => MoveAnswer::Full,
        WebError::Refused { status, code } if status == 409 && code == "not_empty" => {
            MoveAnswer::NotEmpty
        }
        WebError::Refused { status: 409, .. }
        | WebError::NoConnection
        | WebError::Starting { .. } => MoveAnswer::Retry,
        _ => MoveAnswer::Other,
    }
}

async fn ask_move_in(machine: &Machine, bytes: u64, sha256: &str) -> MoveAnswer {
    let mut body = JsonMap::new();
    body.insert("bytes".to_string(), Json::from(bytes));
    body.insert("sha256".to_string(), Json::String(sha256.to_string()));
    let ask = Ask::post("/move-in")
        .query("protocol", "1")
        .json(Json::Object(body));
    match machine.ask(ask).await {
        Ok(answer) => {
            let Some(json) = answer.json.as_ref() else {
                return MoveAnswer::Other;
            };
            match (
                json.get("move").and_then(Json::as_str),
                json.get("have").and_then(Json::as_u64),
                json.get("part_bytes").and_then(Json::as_u64),
            ) {
                (Some(id), Some(have), Some(part_bytes)) => {
                    MoveAnswer::Ready(id.to_string(), have, part_bytes)
                }
                _ => MoveAnswer::Other,
            }
        }
        Err(error) => web_kind(error),
    }
}

async fn send_part(
    machine: &Machine,
    id: &str,
    path: &str,
    from: u64,
    length: u64,
    progress: Option<Arc<dyn Fn(u64, u64) + Send + Sync>>,
) -> MoveAnswer {
    let from_text = from.to_string();
    let mut request = SendFile::new(Method::Put, &format!("/move-in/{id}"), path, from, length)
        .query("protocol", "1")
        .query("from", &from_text);
    if let Some(report) = progress {
        request = request.progress(move |done, total| report(done, total));
    }
    match machine.send(request).await {
        Ok(answer) => match answer
            .json
            .as_ref()
            .and_then(|json| json.get("have"))
            .and_then(Json::as_u64)
        {
            Some(have) => MoveAnswer::Have(have),
            None => MoveAnswer::Retry,
        },
        Err(error) => web_kind(error),
    }
}
async fn ensure_packed(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<blank_protocol::Packed, MovingFailure> {
    let existing = this
        .update(cx, |store, _| {
            let run = store.moving_up.run.as_ref()?;
            if run.serial != serial {
                return None;
            }
            store.moving_up.progress.as_ref()?.packed.clone()
        })
        .ok()
        .flatten();
    if let Some(packed) = existing {
        let whole = std::fs::metadata(&packed.path)
            .map(|meta| meta.is_file() && meta.len() == packed.bytes)
            .unwrap_or(false);
        if whole {
            return Ok(packed);
        }
        this.update(cx, |store, cx| {
            if let Some(progress) = &mut store.moving_up.progress {
                progress.packed = None;
            }
            cx.notify();
        })
        .ok();
    }
    let link = this
        .update(cx, |store, _| store.link.clone())
        .ok()
        .flatten()
        .ok_or(MovingFailure::Other)?;
    let packed = link
        .call::<call::PackUp>(Nothing {})
        .await
        .map_err(|_| MovingFailure::Other)?;
    this.update(cx, |store, cx| {
        if let Some(progress) = &mut store.moving_up.progress {
            progress.packed = Some(packed.clone());
        }
        cx.notify();
    })
    .ok();
    Ok(packed)
}

fn machine_for(this: &WeakEntity<Store>, cx: &mut AsyncApp, serial: u64) -> Option<Machine> {
    this.update(cx, |store, _| {
        let run = store.moving_up.run.as_ref()?;
        if run.serial != serial {
            return None;
        }
        let config = store.sign_in_service();
        let service = Service::new(config.issuer, config.client);
        let passes = CloudPasses::new(
            run.workspace.id.clone(),
            store.load_kept(),
            service,
            store.cloud.service.clone(),
        );
        Some(Machine::new(passes))
    })
    .ok()
    .flatten()
}

async fn step_copying_data(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<StepEnd, MovingFailure> {
    let packed = ensure_packed(this, cx, serial).await?;
    let machine = machine_for(this, cx, serial).ok_or(MovingFailure::Other)?;
    let started = Instant::now();
    let (mut id, mut have, mut part_bytes) = loop {
        match ask_move_in(&machine, packed.bytes, &packed.sha256).await {
            MoveAnswer::Ready(id, have, part_bytes) => break (id, have, part_bytes.max(1)),
            MoveAnswer::NotEmpty => return Ok(StepEnd::NotEmpty),
            MoveAnswer::Full => return Err(MovingFailure::Full),
            MoveAnswer::Retry => {
                if started.elapsed() >= COPY_STALL {
                    return Err(MovingFailure::Internet);
                }
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
            }
            MoveAnswer::Have(_) | MoveAnswer::Other => return Err(MovingFailure::Other),
        }
    };
    this.update(cx, |store, cx| {
        if let Some(progress) = &mut store.moving_up.progress {
            progress.move_id = Some(id.clone());
            progress.part_bytes = part_bytes;
            progress.have = have;
        }
        cx.notify();
    })
    .ok();
    let end = packed.files_from.min(packed.bytes);
    let mut last_gain = Instant::now();
    let mut wait = Duration::from_millis(300);
    while have < end {
        let length = part_bytes.min(end - have);
        match send_part(&machine, &id, &packed.path, have, length, None).await {
            MoveAnswer::Have(next) => {
                let next = next.min(end).max(have);
                if next > have {
                    last_gain = Instant::now();
                    wait = Duration::from_millis(300);
                }
                have = next;
            }
            MoveAnswer::NotEmpty => return Ok(StepEnd::NotEmpty),
            MoveAnswer::Full => return Err(MovingFailure::Full),
            MoveAnswer::Retry | MoveAnswer::Other | MoveAnswer::Ready(..) => {
                if last_gain.elapsed() >= COPY_STALL {
                    return Err(MovingFailure::Internet);
                }
                cx.background_executor().timer(wait).await;
                wait = (wait * 2).min(Duration::from_secs(2));
                match ask_move_in(&machine, packed.bytes, &packed.sha256).await {
                    MoveAnswer::Ready(now_id, now_have, now_part) => {
                        id = now_id;
                        part_bytes = now_part.max(1);
                        if now_have > have {
                            have = now_have.min(end);
                            last_gain = Instant::now();
                            wait = Duration::from_millis(300);
                        }
                    }
                    MoveAnswer::NotEmpty => return Ok(StepEnd::NotEmpty),
                    MoveAnswer::Full => return Err(MovingFailure::Full),
                    _ => {}
                }
                if last_gain.elapsed() >= COPY_STALL {
                    return Err(MovingFailure::Internet);
                }
            }
        }
        this.update(cx, |store, cx| {
            if let Some(progress) = &mut store.moving_up.progress {
                progress.move_id = Some(id.clone());
                progress.part_bytes = part_bytes;
                progress.have = have;
            }
            cx.notify();
        })
        .ok();
    }
    Ok(StepEnd::Next(if packed.files_from < packed.bytes {
        MovingStep::CopyingFiles
    } else {
        MovingStep::Checking
    }))
}

fn files_copied(packed: &blank_protocol::Packed, have: u64) -> u64 {
    if packed.files == 0 {
        return 0;
    }
    let stretch = packed.bytes.saturating_sub(packed.files_from);
    if stretch == 0 {
        return packed.files;
    }
    let done = have.saturating_sub(packed.files_from).min(stretch);
    ((u128::from(done) * u128::from(packed.files)) / u128::from(stretch)) as u64
}

async fn step_copying_files(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<StepEnd, MovingFailure> {
    let packed = ensure_packed(this, cx, serial).await?;
    let machine = machine_for(this, cx, serial).ok_or(MovingFailure::Other)?;
    let started = Instant::now();
    let (mut id, mut have, mut part_bytes) = loop {
        match ask_move_in(&machine, packed.bytes, &packed.sha256).await {
            MoveAnswer::Ready(id, have, part_bytes) => break (id, have, part_bytes.max(1)),
            MoveAnswer::NotEmpty => return Ok(StepEnd::NotEmpty),
            MoveAnswer::Full => return Err(MovingFailure::Full),
            MoveAnswer::Retry => {
                if started.elapsed() >= COPY_STALL {
                    return Err(MovingFailure::Internet);
                }
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
            }
            MoveAnswer::Have(_) | MoveAnswer::Other => return Err(MovingFailure::Other),
        }
    };
    let done = Arc::new(AtomicU64::new(have));
    let sending = Arc::new(AtomicBool::new(true));
    let watched = packed.clone();
    let bytes = done.clone();
    let sending_watch = sending.clone();
    this.update(cx, |_, cx| {
        cx.spawn(async move |this, cx| {
            let mut last = u64::MAX;
            loop {
                let copied = files_copied(&watched, bytes.load(Ordering::Relaxed));
                if copied != last {
                    last = copied;
                    this.update(cx, |store, cx| {
                        if let Some(run) = store
                            .moving_up
                            .run
                            .as_mut()
                            .filter(|run| run.serial == serial)
                        {
                            run.state.set_files(copied, watched.files);
                            cx.notify();
                        }
                    })
                    .ok();
                }
                if !sending_watch.load(Ordering::Relaxed) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
        })
        .detach();
    })
    .ok();
    let end = packed.bytes;
    let mut last_gain = Instant::now();
    let mut wait = Duration::from_millis(300);
    let mut not_empty = false;
    let outcome: Result<(), MovingFailure> = async {
        while have < end {
            this.update(cx, |store, cx| {
                if let Some(run) = store.moving_up.run.as_mut().filter(|r| r.serial == serial) {
                    run.state
                        .set_files(files_copied(&packed, have), packed.files);
                }
                if let Some(progress) = &mut store.moving_up.progress {
                    progress.move_id = Some(id.clone());
                    progress.part_bytes = part_bytes;
                    progress.have = have;
                }
                cx.notify();
            })
            .ok();
            let length = part_bytes.min(end - have);
            let base = have;
            let count = done.clone();
            let report: Arc<dyn Fn(u64, u64) + Send + Sync> = Arc::new(move |sent, _| {
                count.store(base.saturating_add(sent), Ordering::Relaxed);
            });
            match send_part(&machine, &id, &packed.path, have, length, Some(report)).await {
                MoveAnswer::Have(next) => {
                    let next = next.min(end).max(have);
                    if next > have {
                        last_gain = Instant::now();
                        wait = Duration::from_millis(300);
                    }
                    have = next;
                }
                MoveAnswer::NotEmpty => {
                    not_empty = true;
                    break;
                }
                MoveAnswer::Full => return Err(MovingFailure::Full),
                MoveAnswer::Retry | MoveAnswer::Other | MoveAnswer::Ready(..) => {
                    if last_gain.elapsed() >= COPY_STALL {
                        return Err(MovingFailure::Internet);
                    }
                    cx.background_executor().timer(wait).await;
                    wait = (wait * 2).min(Duration::from_secs(2));
                    match ask_move_in(&machine, packed.bytes, &packed.sha256).await {
                        MoveAnswer::Ready(now_id, now_have, now_part) => {
                            id = now_id;
                            part_bytes = now_part.max(1);
                            if now_have > have {
                                have = now_have.min(end);
                                last_gain = Instant::now();
                                wait = Duration::from_millis(300);
                            }
                        }
                        MoveAnswer::NotEmpty => {
                            not_empty = true;
                            break;
                        }
                        MoveAnswer::Full => return Err(MovingFailure::Full),
                        _ => {}
                    }
                    if last_gain.elapsed() >= COPY_STALL {
                        return Err(MovingFailure::Internet);
                    }
                }
            }
            done.store(have, Ordering::Relaxed);
        }
        Ok(())
    }
    .await;
    sending.store(false, Ordering::Relaxed);
    outcome?;
    if not_empty {
        return Ok(StepEnd::NotEmpty);
    }
    this.update(cx, |store, cx| {
        if let Some(run) = store.moving_up.run.as_mut().filter(|r| r.serial == serial) {
            run.state.set_files(packed.files, packed.files);
        }
        if let Some(progress) = &mut store.moving_up.progress {
            progress.have = have;
        }
        cx.notify();
    })
    .ok();
    Ok(StepEnd::Next(MovingStep::Checking))
}

fn refused_move(status: u16, code: &str) -> Option<MoveAnswer> {
    if status == 507 || code == "full" {
        Some(MoveAnswer::Full)
    } else if status == 409 && code == "not_empty" {
        Some(MoveAnswer::NotEmpty)
    } else {
        None
    }
}

async fn step_checking(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<StepEnd, MovingFailure> {
    let packed = ensure_packed(this, cx, serial).await?;
    let machine = machine_for(this, cx, serial).ok_or(MovingFailure::Other)?;
    let id = this
        .update(cx, |store, _| {
            store.moving_up.progress.as_ref()?.move_id.clone()
        })
        .ok()
        .flatten();
    let id = match id {
        Some(id) => id,
        None => match ask_move_in(&machine, packed.bytes, &packed.sha256).await {
            MoveAnswer::Ready(id, _, _) => id,
            MoveAnswer::NotEmpty => return Ok(StepEnd::NotEmpty),
            MoveAnswer::Full => return Err(MovingFailure::Full),
            _ => return Err(MovingFailure::Other),
        },
    };
    let mut last_answer = Instant::now();
    loop {
        let open = Ask::post(&format!("/move-in/{id}/open")).query("protocol", "1");
        match machine.ask(open).await {
            Ok(_) => break,
            Err(WebError::Refused { status, code }) => {
                if let Some(answer) = refused_move(status, &code) {
                    return match answer {
                        MoveAnswer::NotEmpty => Ok(StepEnd::NotEmpty),
                        MoveAnswer::Full => Err(MovingFailure::Full),
                        _ => Err(MovingFailure::Other),
                    };
                }
                if (status == 409 && (code == "failed" || code == "elsewhere"))
                    || (status == 404 && code == "no_move")
                {
                    let redo = this
                        .update(cx, |store, cx| {
                            let Some(progress) = &mut store.moving_up.progress else {
                                return false;
                            };
                            if progress.redid_copy {
                                return false;
                            }
                            progress.redid_copy = true;
                            progress.move_id = None;
                            progress.part_bytes = 0;
                            progress.have = 0;
                            progress.open_asked = false;
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if redo {
                        return Ok(StepEnd::Next(MovingStep::CopyingData));
                    }
                }
                return Err(MovingFailure::Other);
            }
            Err(WebError::NoConnection | WebError::Starting { .. }) => {
                if last_answer.elapsed() >= RESTART_WAIT {
                    return Err(MovingFailure::Other);
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
            Err(_) => return Err(MovingFailure::Other),
        }
    }
    this.update(cx, |store, cx| {
        if let Some(progress) = &mut store.moving_up.progress {
            progress.open_asked = true;
        }
        cx.notify();
    })
    .ok();
    let mut reopened = 0u8;
    loop {
        let ask = Ask::get(&format!("/move-in/{id}")).query("protocol", "1");
        match machine.ask(ask).await {
            Ok(answer) => {
                last_answer = Instant::now();
                let json = answer.json.as_ref();
                let step = json
                    .and_then(|json| json.get("step"))
                    .and_then(Json::as_str)
                    .unwrap_or("");
                match step {
                    "open" => return Ok(StepEnd::Next(MovingStep::Opening)),
                    "failed" => {
                        let code = json
                            .and_then(|json| json.get("error"))
                            .and_then(Json::as_str)
                            .unwrap_or("");
                        return match code {
                            "full" => Err(MovingFailure::Full),
                            "not_empty" => Ok(StepEnd::NotEmpty),
                            _ => Err(MovingFailure::Other),
                        };
                    }
                    "arriving" => {
                        if reopened >= 3 {
                            return Err(MovingFailure::Other);
                        }
                        reopened += 1;
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                        let open = Ask::post(&format!("/move-in/{id}/open")).query("protocol", "1");
                        match machine.ask(open).await {
                            Ok(_) => last_answer = Instant::now(),
                            Err(WebError::Refused { status, code }) => {
                                if let Some(answer) = refused_move(status, &code) {
                                    return match answer {
                                        MoveAnswer::NotEmpty => Ok(StepEnd::NotEmpty),
                                        MoveAnswer::Full => Err(MovingFailure::Full),
                                        _ => Err(MovingFailure::Other),
                                    };
                                }
                                if !(status == 409 && code == "failed") {
                                    return Err(MovingFailure::Other);
                                }
                            }
                            Err(WebError::NoConnection | WebError::Starting { .. }) => {
                                if last_answer.elapsed() >= RESTART_WAIT {
                                    return Err(MovingFailure::Other);
                                }
                            }
                            Err(_) => return Err(MovingFailure::Other),
                        }
                    }
                    "unpacking" | "checking" => {}
                    _ => return Err(MovingFailure::Other),
                }
            }
            Err(WebError::Refused { status, code }) => {
                if let Some(answer) = refused_move(status, &code) {
                    return match answer {
                        MoveAnswer::NotEmpty => Ok(StepEnd::NotEmpty),
                        MoveAnswer::Full => Err(MovingFailure::Full),
                        _ => Err(MovingFailure::Other),
                    };
                }
                return Err(MovingFailure::Other);
            }
            Err(WebError::NoConnection | WebError::Starting { .. }) => {
                if last_answer.elapsed() >= RESTART_WAIT {
                    return Err(MovingFailure::Other);
                }
            }
            Err(_) => return Err(MovingFailure::Other),
        }
        cx.background_executor().timer(Duration::from_secs(1)).await;
    }
}

impl Store {
    /// Ends the move `serial` with `success` and leaves the moving screen to the windows.
    pub(crate) fn finish_move(&mut self, serial: u64, success: bool, cx: &mut Context<Self>) {
        if self
            .moving_up
            .run
            .as_ref()
            .is_none_or(|run| run.serial != serial)
        {
            return;
        }
        self.moving_up.run = None;
        self.moving_up.prepare = None;
        self.moving_up.progress = None;
        self.moving_up.finished = Some(MoveFinished { serial, success });
        cx.notify();
    }
}

async fn step_opening(
    this: &WeakEntity<Store>,
    cx: &mut AsyncApp,
    serial: u64,
) -> Result<StepEnd, MovingFailure> {
    let (workspace, copy_path) = this
        .update(cx, |store, _| {
            let run = store.moving_up.run.as_ref()?;
            if run.serial != serial {
                return None;
            }
            let path = store
                .moving_up
                .progress
                .as_ref()?
                .packed
                .as_ref()?
                .path
                .clone();
            Some((run.workspace.clone(), path))
        })
        .ok()
        .flatten()
        .ok_or(MovingFailure::Other)?;
    let _ = std::fs::remove_file(&copy_path);
    this.update(cx, |store, cx| {
        store.go_to_cloud(
            Workspace {
                id: workspace.id.clone(),
                state: WorkspaceState::Ready,
                role: Role::Admin,
            },
            cx,
        );
    })
    .ok();
    let deadline = Instant::now() + SERVER_WAIT;
    loop {
        let open = this
            .update(cx, |store, _| {
                store.is_on_cloud() && store.cloud.line_ever_open && store.link.is_some()
            })
            .unwrap_or(false);
        if open {
            break;
        }
        if Instant::now() >= deadline {
            return Err(MovingFailure::Slow);
        }
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
    let connection = this
        .update(cx, |store, _| store.link.clone())
        .ok()
        .flatten();
    let (config, kept, cloud) = this
        .update(cx, |store, _| {
            (
                store.sign_in_service(),
                store.load_kept(),
                store.cloud.service.clone(),
            )
        })
        .map_err(|_| MovingFailure::Other)?;
    let mut emails = Vec::new();
    let mut people_read = false;
    for attempt in 0..3 {
        let config = config.clone();
        let kept = kept.clone();
        let cloud = cloud.clone();
        if let Ok(people) = cx
            .background_spawn(async move {
                let service = Service::new(config.issuer, config.client);
                blank_client::block_on(async move { cloud.people_kept(&kept, &service).await })
            })
            .await
        {
            emails = people
                .people
                .into_iter()
                .filter(|person| !matches!(person.state, PersonState::Owner))
                .map(|person| person.email)
                .collect();
            people_read = true;
            break;
        }
        if attempt < 2 {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
        }
    }
    if people_read && let Some(connection) = connection {
        for attempt in 0..3 {
            if connection
                .call::<call::Team>(TeamAsk {
                    emails: emails.clone(),
                })
                .await
                .is_ok()
            {
                break;
            }
            if attempt < 2 {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
            }
        }
    }
    this.update(cx, |store, cx| store.finish_move(serial, true, cx))
        .ok();
    Ok(StepEnd::Next(MovingStep::Opening))
}

/// Tells the Cloud service that this person wants `seats` seats once Cloud opens. Gives
/// back whether it arrived.
pub fn register_interest(
    store: &Entity<Store>,
    seats: u32,
    cx: &mut Context<BlankWindow>,
) -> Task<bool> {
    let store = store.read(cx);
    let config = store.sign_in_service();
    let service = Service::new(config.issuer, config.client);
    let cloud = store.cloud.service.clone();
    let kept = store.load_kept();
    cx.background_spawn(async move {
        let told = cloud.interest_kept(&kept, &service, u64::from(seats));
        blank_client::block_on(told).is_ok()
    })
}

/// What asking for the payment page ended with.
pub enum CheckoutResult {
    /// The payment page was opened in the browser.
    Opened,
    /// This account already has a workspace that is not closed.
    Already,
    /// The payment page could not be had.
    Failed,
}

/// Asks the Cloud service for the payment page for `seats`, with the time zone of this
/// computer's workspace, and opens it in the person's browser.
pub fn checkout(
    store: Entity<Store>,
    seats: u32,
    cx: &mut Context<BlankWindow>,
) -> Task<CheckoutResult> {
    cx.spawn(async move |_this, cx| {
        let Some((link, cloud, kept, service)) = store.read_with(cx, |store, _| {
            let config = store.sign_in_service();
            Some((
                store.link.clone()?,
                store.cloud.service.clone(),
                store.load_kept(),
                Service::new(config.issuer, config.client),
            ))
        }) else {
            return CheckoutResult::Failed;
        };
        let Ok(holds) = link.call::<call::Holds>(Nothing {}).await else {
            return CheckoutResult::Failed;
        };
        let result = cx
            .background_spawn(async move {
                blank_client::block_on(async move {
                    cloud
                        .checkout_kept(&kept, &service, u64::from(seats), &holds.time_zone)
                        .await
                })
            })
            .await;
        match result {
            Ok(checkout) => {
                let url = checkout.url;
                let opened = cx
                    .background_spawn(async move { blank_client::open_in_browser(&url) })
                    .await;
                if opened.is_ok() {
                    CheckoutResult::Opened
                } else {
                    CheckoutResult::Failed
                }
            }
            Err(blank_client::CallError::Already) => {
                store.update(cx, |store, cx| store.ask_me(cx));
                CheckoutResult::Already
            }
            Err(_) => CheckoutResult::Failed,
        }
    })
}
