//! What every connection to the server shares.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_agent::{Handback, LookStop, SetupEnd, offers};
use blank_core::{
    AiSetup, AiStanding, AiState, FailedSetup, SetupFailure, SetupStep, SignInPage, Turn, TurnState,
};
use blank_db::{Account, Database, OwnerClaim};
use blank_protocol::{
    AccountStanding, Ais, Failure, Notice, SignInCode, SignInService, SignInUrl, Status,
    WorkspacePhase, code,
};
use rand::{RngExt, distr::Alphanumeric};
use tokio::sync::{Notify, mpsc, watch};

use crate::{
    files::FileTurn, machine::Machine, pass::Claims, person::Person, sign_in::SignIn,
    tools::OpenFor, whatsapp::library::OneChat,
};

/// Who asked one call of the server: their part, and the pass they came in with on a
/// machine before their part is made.
#[derive(Clone)]
pub(crate) struct Caller {
    pub(crate) person: Option<Arc<Person>>,
    pub(crate) claims: Option<Claims>,
}

/// How long a look that waits for another look to end may wait.
const LOOK_FRESH_WAIT: Duration = Duration::from_secs(60);

/// How often a look that waits for another look to end checks whether it was told to give
/// up.
const LOOK_WAIT_STEP: Duration = Duration::from_millis(10);

/// How long stopping a set-up waits for its thread to end.
const SETUP_STOP_WAIT: Duration = Duration::from_secs(10);

/// How many turns that are over the app is told of. Turns that are not over are all told.
pub(crate) const KEPT_TURNS: u32 = 8;

/// How long a running turn may go without a sign of life from its AI before it is quiet.
pub(crate) const QUIET_AFTER: Duration = Duration::from_secs(180);

/// What the server knows of a running turn's signs of life.
pub(crate) struct Signs {
    /// When the AI last showed a sign of life, on a clock that cannot jump.
    pub(crate) last: Instant,
    /// The same time on the wall clock, in seconds since 1970 (UTC).
    pub(crate) at: u64,
    /// How many calls to Blank's tools from the turn's session are open now.
    pub(crate) open: usize,
    /// Wakes whoever judges the turn's silence when a sign of life comes.
    pub(crate) woken: Arc<Notify>,
}

/// Whether a turn that last showed life at `last` is quiet at `now`, with `open` calls to
/// Blank's tools open. While a call is open the turn is not quiet.
pub(crate) fn is_quiet(last: Instant, now: Instant, open: usize) -> bool {
    open == 0 && now.saturating_duration_since(last) >= QUIET_AFTER
}

/// The wall clock's time now, in seconds since 1970 (UTC).
pub(crate) fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// What ticking a step of a turn's plan did.
pub(crate) enum StepTicked {
    /// The step is marked done.
    Ticked,
    /// The plan has no step with that number.
    NoSuchStep,
    /// There is no plan to tick.
    NoPlan,
}

/// What the worker that runs the turns is told.
pub(crate) enum Nudge {
    /// A turn waits to be run.
    Work,
    /// The turn with this id is to be stopped, if it is the one that runs.
    Stop(i64),
}

/// Where the workspace stands.
enum Workspace {
    Opening,
    Open {
        db: Database,
    },
    /// It could not be opened. The text says why.
    Failed(String),
    Closed,
}

/// How a reading made by the AI stands, as its tools leave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadingOutcome {
    /// The reading has not ended yet.
    Open,
    /// A suggestion waits on Today with this id.
    Suggested(i64),
    /// No change is needed.
    Nothing,
}

/// What a reading's pass to the tools carries besides the secret: the thread it reads and
/// what its tools have done so far.
#[derive(Clone)]
pub(crate) struct ReadingPassInfo {
    /// The login whose mailbox is read.
    pub(crate) person: String,
    /// The thread being read.
    pub(crate) thread_id: i64,
    /// The fingerprints of every email in the thread.
    pub(crate) fingerprints: Vec<String>,
    state: Arc<Mutex<ReadingToolState>>,
}

struct ReadingToolState {
    outcome: ReadingOutcome,
    /// The logins whose windows are to read Today again.
    tell: Vec<String>,
}

impl ReadingPassInfo {
    fn add_tell(&self, people: impl IntoIterator<Item = String>) {
        let mut state = self.state.lock().unwrap();
        for person in people {
            if !state.tell.contains(&person) {
                state.tell.push(person);
            }
        }
    }

    /// Notes the suggestion the reading made, and who is to hear of it.
    pub(crate) fn suggested(&self, id: i64, people: impl IntoIterator<Item = String>) {
        self.add_tell(people);
        self.state.lock().unwrap().outcome = ReadingOutcome::Suggested(id);
    }

    /// Notes that the reading needed no change, and who is to hear of it.
    pub(crate) fn nothing(&self, people: impl IntoIterator<Item = String>) {
        self.add_tell(people);
        self.state.lock().unwrap().outcome = ReadingOutcome::Nothing;
    }

    /// Notes that nothing could be suggested, unless a suggestion already stands.
    pub(crate) fn nothing_unless_suggested(&self) {
        let mut state = self.state.lock().unwrap();
        if state.outcome == ReadingOutcome::Open {
            state.outcome = ReadingOutcome::Nothing;
        }
    }

    /// How the reading stands now and who is to hear of it.
    pub(crate) fn outcome(&self) -> (ReadingOutcome, Vec<String>) {
        let state = self.state.lock().unwrap();
        (state.outcome, state.tell.clone())
    }
}

/// A reading's pass to Blank's tools, which ends when it is closed or dropped by its holder.
pub(crate) struct ReadingPass {
    pub(crate) secret: String,
    pub(crate) info: ReadingPassInfo,
}

/// One session's pass to Blank's tools.
struct ToolPass {
    /// What the session shows to be let in.
    secret: String,
    /// The login of the person whose request the session works for.
    login: String,
    /// The AI the session runs on, by the name of its adapter.
    agent: String,
    /// The turn the session works on. The tools can be used only while there is one.
    turn: Option<i64>,
    /// What this pass is for when it belongs to a reading, rather than a request.
    reading: Option<ReadingPassInfo>,
    /// The chat of WhatsApp it is for, when it belongs to the reading of one.
    chat: Option<OneChat>,
}

/// How setting the AI up stands, as the server keeps it.
#[derive(Default)]
struct Setup {
    /// Whether a set-up is under way.
    underway: bool,
    /// The AI the set-up is for, or that the last one was for.
    agent: Option<String>,
    /// The part of the set-up that is under way now, when one is known.
    step: Option<SetupStep>,
    /// What the last set-up did not get through.
    failed: Option<FailedSetup>,
    /// The page the AI's sign-in waits at, when it opens on another computer.
    page: Option<SignInPage>,
    /// Carries what the browser brings back to the AI's sign-in program while one waits.
    handback: Option<Handback>,
    /// Tells the set-up that is under way to give up.
    stop: LookStop,
    /// Tells when the thread of the set-up that is under way has ended.
    done: Option<Arc<(Mutex<bool>, Condvar)>>,
    /// The thread of the set-up that is under way.
    handle: Option<JoinHandle<()>>,
}

/// How a set-up ended.
enum SetupOutcome {
    /// Every part it needed got through.
    Through,
    /// It was told to give up.
    Stopped,
    /// A part did not get through, and why.
    Failed(FailedSetup),
}

/// What every connection shares: the secret, the workspace and the notices.
pub(crate) struct Shared {
    /// What the app shows to be let in.
    secret: String,
    /// The AIs this server offers, by the names of their adapters, in the order offered.
    offered: Vec<String>,
    /// The AI that what people ask for runs on, by the name of its adapter.
    chosen: Mutex<String>,
    /// Whether a person picked the chosen AI yet. False while it is only the default.
    picked: AtomicBool,
    /// The workspace's folder, where the chosen AI is kept.
    folder: Option<PathBuf>,
    /// Whether the AI's sign-in page opens on another computer.
    page_on_another_computer: bool,
    workspace: RwLock<Workspace>,
    /// The day the app was last told, as Today's title says it. `None` until it asked.
    day: Mutex<Option<String>>,
    /// How each offered AI stands, as the last look found it. An AI is missing until it
    /// was looked at.
    ais: Mutex<HashMap<String, AiStanding>>,
    /// Whether a look at how the AI stands is under way, and wakes whoever waits for it.
    looking: Mutex<bool>,
    /// Wakes whoever waits for a look that is under way to end.
    look_cond: Condvar,
    /// How many looks have finished, so that an ask that waits for one knows it is over.
    looks: watch::Sender<u64>,
    /// Changes when the workspace opens, fails or closes, so waiting lines look again.
    workspace_wake: watch::Sender<u64>,
    /// Tells a look at how the AI stands to give up when the server is told to stop.
    look_stop: LookStop,
    /// How setting the AI up stands.
    setup: Mutex<Setup>,
    /// How signing in to Blank stands.
    sign_in: SignIn,
    /// The one person of a server that is not a machine.
    pub(crate) local: Arc<Person>,
    /// On a machine, the parts of people who have a line or a request under way.
    people: Mutex<HashMap<String, Weak<Person>>>,
    /// Held while a person's part is looked for or made, so two lines share one part.
    person_lock: tokio::sync::Mutex<()>,
    /// Where the worker that runs the turns is told of work.
    nudges: mpsc::UnboundedSender<Nudge>,
    /// The passes to Blank's tools: one for each session with an AI.
    tool_passes: Mutex<Vec<ToolPass>>,
    /// The folders and editors each running request holds.
    file_turns: Mutex<HashMap<i64, Arc<FileTurn>>>,
    /// How a machine lets people in, when this server runs as one.
    machine: Option<Machine>,
    /// Whether the business is being packed to move to Cloud.
    moving: AtomicBool,
    /// Held while the worker claims a request, so a pack stops it at once.
    moving_gate: tokio::sync::Mutex<()>,
    /// Held by a pack or a carry on, so two never race.
    packing: tokio::sync::Mutex<()>,
    /// Whether the server was asked to end by itself after a business moved in.
    stop_requested: AtomicBool,
    /// Wakes whoever waits for the server to end after a business moved in.
    stop_notify: Notify,
    /// Whether a backup is to be asked for once the moved-in business is open.
    backup_after_move: AtomicBool,
    /// Why opening a copy in place of the workspace did not work, when it did not.
    copy_problem: Mutex<Option<String>>,
    /// How each person's mail fetch stands, and the tasks that keep them up to date.
    pub(crate) mail: crate::mail::Runners,
    /// The one worker that reads threads for the AI.
    pub(crate) mail_readings: crate::mail_readings::Worker,
    /// What WhatsApp keeps while the server runs.
    pub(crate) whatsapp: crate::whatsapp::WhatsApp,
    /// What runs the actions with a time.
    pub(crate) scheduled: crate::scheduled::Scheduler,
    /// Where a session with an AI reaches Blank's tools, once the server listens.
    tools_url: Mutex<Option<String>>,
    /// Whether this server opens a throwaway setup preview workspace.
    preview: AtomicBool,
}

impl Shared {
    pub(crate) fn new(
        secret: String,
        agent: Option<String>,
        offered: Option<Vec<String>>,
        nudges: mpsc::UnboundedSender<Nudge>,
        sign_in: Option<SignInService>,
        folder: Option<PathBuf>,
        page_on_another_computer: bool,
    ) -> Shared {
        let (offered, chosen, picked) = match agent {
            Some(agent) => (vec![agent.clone()], agent, false),
            None => {
                let offered: Vec<String> = offered
                    .filter(|names| !names.is_empty())
                    .unwrap_or_else(|| {
                        blank_agent::OFFERED
                            .iter()
                            .map(|name| (*name).to_string())
                            .collect()
                    });
                let saved = folder
                    .as_deref()
                    .and_then(read_chosen)
                    .filter(|name| offered.iter().any(|known| known == name));
                let picked = saved.is_some();
                let chosen = saved.unwrap_or_else(|| offered[0].clone());
                (offered, chosen, picked)
            }
        };
        let (looks, _) = watch::channel(0);
        let (workspace_wake, _) = watch::channel(0);
        Shared {
            secret,
            offered,
            chosen: Mutex::new(chosen),
            picked: AtomicBool::new(picked),
            folder: folder.clone(),
            page_on_another_computer,
            workspace: RwLock::new(Workspace::Opening),
            day: Mutex::new(None),
            ais: Mutex::new(HashMap::new()),
            looking: Mutex::new(false),
            look_cond: Condvar::new(),
            looks,
            workspace_wake,
            look_stop: LookStop::new(),
            setup: Mutex::new(Setup::default()),
            sign_in: SignIn::new(sign_in, folder),
            local: Arc::new(Person::new("admin", true)),
            people: Mutex::new(HashMap::new()),
            person_lock: tokio::sync::Mutex::new(()),
            nudges,
            tool_passes: Mutex::new(Vec::new()),
            file_turns: Mutex::new(HashMap::new()),
            machine: None,
            moving: AtomicBool::new(false),
            moving_gate: tokio::sync::Mutex::new(()),
            packing: tokio::sync::Mutex::new(()),
            stop_requested: AtomicBool::new(false),
            stop_notify: Notify::new(),
            backup_after_move: AtomicBool::new(false),
            copy_problem: Mutex::new(None),
            mail: crate::mail::Runners::new(),
            mail_readings: crate::mail_readings::Worker::new(),
            whatsapp: crate::whatsapp::WhatsApp::new(),
            scheduled: Default::default(),
            tools_url: Mutex::new(None),
            preview: AtomicBool::new(false),
        }
    }

    /// Makes this server the one that opens a throwaway setup preview workspace.
    pub(crate) fn mark_preview(&self) {
        self.preview.store(true, Ordering::SeqCst);
    }

    /// Whether this server opens a throwaway setup preview workspace.
    pub(crate) fn is_preview(&self) -> bool {
        self.preview.load(Ordering::SeqCst)
    }

    /// Makes this server run as a machine, letting people in with passes for `workspace`.
    pub(crate) fn run_as_machine(&mut self, passes: crate::machine::Passes, workspace: String) {
        self.machine = Some(Machine::new(passes, workspace));
    }

    /// Whether this server runs as a machine.
    pub(crate) fn on_machine(&self) -> bool {
        self.machine.is_some()
    }

    /// The workspace's folder, when it is known.
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Whether the business is being packed to move to Cloud.
    pub(crate) fn is_moving(&self) -> bool {
        self.moving.load(Ordering::SeqCst)
    }

    /// Stops new requests from the AI from starting and holds the business still.
    pub(crate) async fn start_moving(&self) {
        let _gate = self.moving_gate.lock().await;
        self.moving.store(true, Ordering::SeqCst);
        self.mail.stop_all();
        self.mail_readings.stop();
        crate::whatsapp::outbox::empty(self);
    }

    /// Lets the business work again after a pack was given up.
    pub(crate) fn stop_moving(self: &Arc<Self>) {
        self.moving.store(false, Ordering::SeqCst);
        self.scheduled.wake();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let shared = self.clone();
            handle.spawn(async move {
                crate::mail::start_all(&shared).await;
                shared.mail_readings.start(shared.clone());
                crate::whatsapp::outbox::refill(&shared).await;
            });
        }
    }

    /// Takes the next request for the AI while fewer than `most` run, unless the business
    /// is moving.
    pub(crate) async fn claim_for_turn(
        &self,
        db: &Database,
        most: usize,
    ) -> anyhow::Result<Option<blank_db::TurnWork>> {
        let _gate = self.moving_gate.lock().await;
        if self.is_moving() {
            return Ok(None);
        }
        db.claim_turn(most).await
    }

    /// Waits to pack or carry on, so two never race.
    pub(crate) async fn packing_lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.packing.lock().await
    }

    /// Asks the server to end by itself with success after a business moved in.
    pub(crate) fn request_stop(&self) {
        self.stop_requested.store(true, Ordering::SeqCst);
        self.stop_notify.notify_one();
    }

    /// Waits until the server was asked to end after a business moved in.
    pub(crate) async fn move_done(&self) {
        loop {
            if self.stop_requested.load(Ordering::SeqCst) {
                return;
            }
            self.stop_notify.notified().await;
        }
    }

    /// Asks for a backup right after the moved-in business opens.
    pub(crate) fn mark_backup_after_move(&self) {
        self.backup_after_move.store(true, Ordering::SeqCst);
    }

    /// Takes whether a backup was asked for after a move in.
    pub(crate) fn take_backup_after_move(&self) -> bool {
        self.backup_after_move.swap(false, Ordering::SeqCst)
    }

    /// Checks a pass at `now`, in seconds since 1970, against the machine's keys.
    pub(crate) fn machine_pass(&self, shown: &str, now: i64) -> Option<Claims> {
        self.machine
            .as_ref()
            .and_then(|machine| machine.check(shown, now))
    }

    /// Keeps the copy job a machine runs.
    pub(crate) fn set_backups(&self, backups: Arc<crate::backup::Backups>) {
        if let Some(machine) = &self.machine {
            machine.set_backups(backups);
        }
    }

    /// The copy job a machine runs, when this server is a machine.
    pub(crate) fn backups(&self) -> Option<Arc<crate::backup::Backups>> {
        self.machine.as_ref().and_then(|machine| machine.backups())
    }

    /// Makes the workspace's people besides the owner be exactly `emails`, stops what
    /// those taken off asked the AI and tells everybody the workspace changed.
    pub(crate) async fn set_team(&self, emails: &[String]) -> Result<(), Failure> {
        let Some(db) = self.database() else {
            return Err(Failure::new(code::NOT_OPEN, "The workspace is not open."));
        };
        let removed = db.set_team(emails).await.map_err(|error| {
            let reason = format!("{error:#}");
            tracing::warn!(%reason, "the team could not be changed");
            if reason.contains("not a plausible email address") {
                Failure::new(
                    code::INVALID_PARAMS,
                    "That is not a plausible email address.".to_string(),
                )
            } else {
                Failure::new(code::FAILED, "The team could not be changed.".to_string())
            }
        })?;
        for login in &removed {
            self.mail.stop(login);
            if let Some(folder) = self.folder()
                && let Err(error) = crate::mail_secrets::forget(folder, login)
            {
                tracing::warn!(
                    reason = %error,
                    "the mail secret of a person taken off could not be forgotten"
                );
            }
        }
        let revoked = self.revoke_parts(&removed);
        if !removed.is_empty() {
            let active = db.active_turns_of(&removed).await.unwrap_or_else(|error| {
                tracing::warn!(reason = %format!("{error:#}"), "the turns of people taken off could not be read");
                Vec::new()
            });
            for (id, login, status) in active {
                if status == "queued" {
                    match db.drop_turn_owned(id, &login).await {
                        Ok(Some(turn)) => {
                            if let Some(part) = revoked.iter().find(|part| part.login() == login) {
                                part.keep(turn);
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(turn = id, reason = %format!("{error:#}"), "a waiting turn of a person taken off could not be taken out");
                        }
                    }
                } else {
                    self.nudge(Nudge::Stop(id));
                }
            }
        }
        self.recheck_people().await;
        self.tell(Notice::Changed);
        Ok(())
    }

    /// Turns away the people with these logins and answers the parts it let go of.
    fn revoke_parts(&self, logins: &[String]) -> Vec<Arc<Person>> {
        let mut revoked = Vec::new();
        if self.on_machine() {
            let mut people = self.people.lock().unwrap();
            for login in logins {
                if let Some(person) = people.remove(login).and_then(|weak| weak.upgrade())
                    && person.revoke()
                {
                    revoked.push(person);
                }
            }
        }
        revoked
    }

    /// Says that the person with `claims` is signed in.
    pub(crate) fn machine_signed_in(&self, claims: &Claims) {
        if self.local.set_account(standing_of_claims(claims)) {
            self.tell_status();
        }
    }

    /// The word `/up` gives for where opening the workspace stands, without a reason.
    pub(crate) fn up_phase(&self) -> &'static str {
        match &*self.workspace.read().unwrap() {
            Workspace::Opening => "opening",
            Workspace::Open { .. } => "open",
            Workspace::Failed(_) | Workspace::Closed => "failed",
        }
    }

    /// Begins keeping the files and editors for the request with this id.
    pub(crate) fn begin_file_turn(&self, turn: i64, context: &str) {
        let state = FileTurn::new(self.folder.as_deref(), context, turn);
        self.file_turns
            .lock()
            .unwrap()
            .insert(turn, Arc::new(state));
    }

    /// The folders and editors of the request with this id, while it runs.
    pub(crate) fn file_turn(&self, turn: i64) -> Option<Arc<FileTurn>> {
        self.file_turns.lock().unwrap().get(&turn).cloned()
    }

    /// Whether a request that still runs may have the file at `path` open.
    pub(crate) fn file_in_use(&self, path: &Path) -> bool {
        let turns = self.file_turns.lock().unwrap();
        turns.values().any(|turn| turn.uses(path))
    }

    /// Ends the editors of the request with this id, however it ended.
    pub(crate) fn end_file_turn(&self, turn: i64) {
        let state = self.file_turns.lock().unwrap().remove(&turn);
        if let Some(state) = state {
            state.end();
        }
    }

    /// Ends every editor program the running requests still hold.
    pub(crate) fn end_file_turns(&self) {
        let all: Vec<Arc<FileTurn>> = self
            .file_turns
            .lock()
            .unwrap()
            .drain()
            .map(|(_, state)| state)
            .collect();
        for state in all {
            state.end();
        }
    }

    /// Begins signing in: answers where the browser should go, or fails plainly when this
    /// server asks for no sign-in or the service cannot be reached.
    pub(crate) async fn sign_in_begin(&self, redirect: String) -> Result<SignInUrl, Failure> {
        let Some(service) = self.sign_in.service() else {
            return Err(no_sign_in());
        };
        if !redirect.starts_with("http://127.0.0.1:") {
            return Err(Failure::new(
                code::INVALID_PARAMS,
                "The sign-in address must be on this computer.".to_string(),
            ));
        }
        let before = self.sign_in.standing();
        match service.begin(&redirect).await {
            Ok(started) => {
                let url = started.url.clone();
                self.sign_in.remember(started, redirect);
                if !matches!(before, AccountStanding::SignedIn { .. }) {
                    self.put_standing(AccountStanding::SignedOut { failed: None });
                }
                tracing::info!("a sign-in attempt waits for the browser");
                Ok(SignInUrl { url })
            }
            Err(broken) => {
                let failure = broken.failure();
                tracing::warn!(?failure, "signing in could not begin");
                if !matches!(before, AccountStanding::SignedIn { .. }) {
                    self.put_standing(AccountStanding::SignedOut {
                        failed: Some(failure),
                    });
                }
                let why = match broken {
                    blank_account::Broken::Unreachable => {
                        "The sign-in service could not be reached."
                    }
                    _ => "The sign-in service refused the request.",
                };
                Err(Failure::new(code::FAILED, why.to_string()))
            }
        }
    }

    /// Whether `method` is refused because this server asks for sign-in and nobody is
    /// signed in.
    pub(crate) fn refuses(&self, method: &str) -> bool {
        self.sign_in.refuses(method)
    }

    /// Renews the kept account in the background at start, once the workspace's folder has
    /// been read. An unreachable service leaves the person signed in; a refresh token the
    /// service says is no good is forgotten.
    pub(crate) async fn refresh_at_start(&self) {
        let Some(service) = self.sign_in.service() else {
            return;
        };
        let Some(kept) = self.sign_in.kept() else {
            return;
        };
        if kept.refresh_token().is_none() {
            return;
        }
        match kept.access_token(service).await {
            Ok(_) => tracing::info!("the kept account was renewed"),
            Err(blank_account::AccessError::SignInAgain) if kept.refresh_token().is_none() => {
                tracing::warn!("the kept account is no longer accepted");
                self.sign_in.forget();
                self.put_standing(AccountStanding::SignedOut { failed: None });
            }
            Err(error) => {
                tracing::warn!(?error, "the kept account could not be renewed");
            }
        }
    }

    /// Ends signing in with the code and state the browser came back with, and answers the
    /// status. A failed attempt leaves the standing signed out, and why.
    pub(crate) async fn sign_in_finish(&self, asked: SignInCode) -> Result<Status, Failure> {
        let Some(service) = self.sign_in.service() else {
            return Err(no_sign_in());
        };
        let Some(attempt) = self.sign_in.take_attempt(&asked.state) else {
            return Ok(self.attempt_failed(blank_account::Broken::Refused));
        };
        let tokens = match service
            .trade_code(&asked.code, &attempt.redirect, &attempt.verifier)
            .await
        {
            Ok(tokens) => tokens,
            Err(broken) => return Ok(self.attempt_failed(broken)),
        };
        let account = match service.userinfo(&tokens.access).await {
            Ok(account) => account,
            Err(broken) => return Ok(self.attempt_failed(broken)),
        };
        let db_account = blank_db::Account {
            id: account.id.clone(),
            email: account.email.clone(),
            name: account.name.clone(),
        };
        if let Some(db) = self.database() {
            match self.claim(&db, &db_account).await {
                Ok(OwnerClaim::OtherOwner { email }) => return Ok(self.other_owner(email)),
                Ok(OwnerClaim::Claimed(_) | OwnerClaim::Updated(_)) => {}
                Err(error) => {
                    tracing::error!(
                        reason = %format!("{error:#}"),
                        "the workspace owner could not be claimed"
                    );
                    return Err(Failure::new(
                        code::FAILED,
                        "Blank could not check who owns this workspace.".to_string(),
                    ));
                }
            }
        }
        let email = account.email.clone();
        let name = account.name.clone();
        if self.sign_in.keep(tokens.refresh, account).is_err() {
            tracing::warn!("the kept account could not be written");
        }
        self.put_standing(AccountStanding::SignedIn { email, name });
        tracing::info!("signed in");
        Ok(self.status())
    }

    /// Claims the open workspace's ownership for `account`.
    async fn claim(&self, db: &Database, account: &Account) -> anyhow::Result<OwnerClaim> {
        db.claim_owner(account.clone()).await
    }

    /// Forgets the account because the workspace belongs to another one, tells the app
    /// whose workspace it is, and answers the status.
    fn other_owner(&self, email: Option<String>) -> Status {
        tracing::warn!("the workspace belongs to another account");
        self.sign_in.forget();
        self.put_standing(AccountStanding::SignedOut {
            failed: Some(blank_protocol::SignInFailure::OtherOwner { email }),
        });
        self.status()
    }

    /// Keeps a failed attempt's reason in the standing and answers the status.
    fn attempt_failed(&self, broken: blank_account::Broken) -> Status {
        let failure = broken.failure();
        tracing::warn!(?failure, "signing in did not finish");
        self.put_standing(AccountStanding::SignedOut {
            failed: Some(failure),
        });
        self.status()
    }

    /// Signs out: tells the service to revoke the refresh token as best it can, removes
    /// the kept account, stops the work the AI is doing, and answers the status.
    pub(crate) async fn sign_out(&self) -> Result<Status, Failure> {
        let Some(service) = self.sign_in.service() else {
            return Err(no_sign_in());
        };
        if let Some(refresh) = self.sign_in.refresh_token()
            && let Err(broken) = service.revoke(&refresh).await
        {
            tracing::info!(?broken, "the refresh token could not be revoked");
        }
        self.sign_in.forget();
        self.sign_in
            .set_standing(AccountStanding::SignedOut { failed: None });
        self.stop_work().await;
        self.tell_status();
        Ok(self.status())
    }

    /// Gives the app a fresh access token for the account this server keeps.
    pub(crate) async fn account_token(&self) -> Result<blank_protocol::AccountAccess, Failure> {
        let Some(service) = self.sign_in.service() else {
            return Err(no_sign_in());
        };
        let Some(kept) = self.sign_in.kept() else {
            return Err(Failure::new(
                code::NOT_SIGNED_IN,
                "Sign in to Blank first.".to_string(),
            ));
        };
        match kept.access_token(service).await {
            Ok(access) => Ok(blank_protocol::AccountAccess { access }),
            Err(blank_account::AccessError::SignInAgain) => {
                if kept.refresh_token().is_none() {
                    self.sign_in.forget();
                    self.put_standing(AccountStanding::SignedOut { failed: None });
                }
                Err(Failure::new(
                    code::NOT_SIGNED_IN,
                    "Sign in to Blank first.".to_string(),
                ))
            }
            Err(blank_account::AccessError::Unreachable) => Err(Failure::new(
                code::FAILED,
                "The sign-in service could not be reached.".to_string(),
            )),
        }
    }

    /// Hands the app the account this server keeps, without forgetting it here.
    pub(crate) fn account_hand_over(&self) -> Result<blank_protocol::HandedAccount, Failure> {
        if self.sign_in.service().is_none() {
            return Err(no_sign_in());
        }
        let refresh = self.sign_in.refresh_token();
        let account = self.sign_in.account();
        match (refresh, account) {
            (Some(refresh), Some(account)) => Ok(blank_protocol::HandedAccount {
                refresh,
                id: account.id,
                email: account.email,
                name: account.name,
            }),
            _ => Err(Failure::new(
                code::NOT_SIGNED_IN,
                "Sign in to Blank first.".to_string(),
            )),
        }
    }

    /// Stops the turns that wait or run the way the server already stops turns.
    async fn stop_work(&self) {
        let active: Vec<i64> = self
            .local
            .turns
            .lock()
            .unwrap()
            .iter()
            .filter(|turn| !turn.state.is_over())
            .map(|turn| turn.id)
            .collect();
        let Some(db) = self.local.database() else {
            return;
        };
        for id in active {
            if crate::turns::stop(self, &self.local, &db, id)
                .await
                .is_err()
            {
                tracing::warn!(turn = id, "a turn could not be stopped when signing out");
            }
        }
    }

    /// Keeps `standing` as how signing in stands and tells the app when it changed.
    pub(crate) fn put_standing(&self, standing: AccountStanding) {
        if self.sign_in.set_standing(standing) {
            self.tell_status();
        }
    }

    /// Whether `shown` is the secret the app was given.
    pub(crate) fn lets_in(&self, shown: &str) -> bool {
        same(shown.as_bytes(), self.secret.as_bytes())
    }

    /// The AI that what people ask for runs on, by the name of its adapter.
    pub(crate) fn agent(&self) -> String {
        self.chosen.lock().unwrap().clone()
    }

    /// Picks the AI named `adapter` as the chosen one, when this server offers it. Keeps
    /// the pick in the workspace's folder and tells the app.
    pub(crate) fn pick(&self, adapter: &str) -> Result<Status, Failure> {
        if !self.offered.iter().any(|known| known == adapter) {
            return Err(Failure::new(
                code::INVALID_PARAMS,
                format!("This copy of Blank does not offer an AI named {adapter}."),
            ));
        }
        let changed = {
            let mut chosen = self.chosen.lock().unwrap();
            if *chosen == adapter {
                false
            } else {
                *chosen = adapter.to_string();
                true
            }
        };
        let first_pick = !self.picked.swap(true, Ordering::AcqRel);
        if changed || first_pick {
            if let Some(folder) = &self.folder
                && let Err(error) = write_chosen(folder, adapter)
            {
                tracing::warn!(
                    agent = adapter,
                    reason = %format!("{error}"),
                    "the chosen AI could not be kept"
                );
            }
            if changed {
                let mut setup = self.setup.lock().unwrap();
                if setup.underway {
                    setup.stop.stop();
                }
                setup.failed = None;
            }
            tracing::info!(agent = adapter, "the AI was chosen");
            self.tell_status();
        }
        Ok(self.status())
    }

    /// Which AI is chosen and how every offered AI stands, in the order offered.
    pub(crate) fn ais(&self) -> Ais {
        let chosen = self.agent();
        let standings = self.ais.lock().unwrap();
        let ais = self
            .offered
            .iter()
            .map(|agent| {
                standings
                    .get(agent)
                    .cloned()
                    .unwrap_or_else(|| unknown_standing(agent))
            })
            .collect();
        Ais {
            ais,
            chosen,
            picked: self.picked.load(Ordering::Acquire),
        }
    }

    /// How the AI named `agent` stands, as the last look found it.
    pub(crate) fn standing_of(&self, agent: &str) -> Option<AiStanding> {
        self.ais.lock().unwrap().get(agent).cloned()
    }

    /// Whether the last look found `agent` ready. False before a look has said so.
    fn standing_ready(&self, agent: &str) -> bool {
        self.standing_of(agent)
            .is_some_and(|standing| standing.state == AiState::Ready)
    }

    /// Whether the last look found the chosen AI ready. False before a look has said so.
    pub(crate) fn ai_ready(&self) -> bool {
        self.standing_ready(&self.agent())
    }

    /// Takes the database that was started and the turns it holds, or the reason the
    /// workspace could not be opened, and tells the app.
    pub(crate) fn opened(&self, started: anyhow::Result<(Database, Vec<Turn>)>) {
        let workspace = match started {
            Ok((db, turns)) => {
                let (ai_allowed, admin) = if self.is_preview() {
                    (false, true)
                } else {
                    let ai_allowed = match db.block_on(db.ai_allowed()) {
                        Ok(allowed) => allowed,
                        Err(error) => {
                            tracing::warn!(
                                reason = %format!("{error:#}"),
                                "could not ask whether the person may ask the AI"
                            );
                            false
                        }
                    };
                    let admin = match db.block_on(db.person_is_admin()) {
                        Ok(admin) => admin,
                        Err(error) => {
                            tracing::warn!(
                                reason = %format!("{error:#}"),
                                "could not ask whether the person is the workspace's admin"
                            );
                            false
                        }
                    };
                    (ai_allowed, admin)
                };
                tracing::info!(ai_allowed, admin, "the workspace is open");
                self.local.set_flags(ai_allowed, admin);
                self.local.set_database(db.clone());
                self.local.replace_turns(turns);
                Workspace::Open { db }
            }
            Err(error) => {
                let reason = format!("{error:#}");
                tracing::error!(%reason, "the workspace could not be opened");
                Workspace::Failed(reason)
            }
        };
        *self.workspace.write().unwrap() = workspace;
        self.wake_workspace();
        self.claim_on_open();
        self.tell_status();
    }

    /// Claims the workspace for the kept account once the workspace is open. Another owner
    /// signs the account out with that owner's email.
    fn claim_on_open(&self) {
        if self.sign_in.service().is_none() {
            return;
        }
        let Some(account) = self.sign_in.account() else {
            return;
        };
        let Some(db) = self.database() else {
            return;
        };
        match db.block_on(db.claim_owner(account)) {
            Ok(OwnerClaim::Claimed(_) | OwnerClaim::Updated(_)) => {
                tracing::info!("the kept account owns the workspace");
            }
            Ok(OwnerClaim::OtherOwner { email }) => {
                tracing::warn!("the workspace belongs to another account");
                self.sign_in.forget();
                self.sign_in.set_standing(AccountStanding::SignedOut {
                    failed: Some(blank_protocol::SignInFailure::OtherOwner { email }),
                });
            }
            Err(error) => {
                tracing::error!(
                    reason = %format!("{error:#}"),
                    "the workspace owner could not be claimed"
                );
            }
        }
    }

    /// Keeps the reason why opening a copy in place of the workspace did not work, when it
    /// did not, for the app to read in the status.
    pub(crate) fn set_copy_problem(&self, problem: Option<String>) {
        *self.copy_problem.lock().unwrap() = problem;
    }

    /// Where the server stands for one person, or for a line that waits for the workspace
    /// to open with `claims`.
    pub(crate) fn status_for(&self, person: Option<&Person>, claims: Option<&Claims>) -> Status {
        let (workspace, mut ai_allowed, admin) = match &*self.workspace.read().unwrap() {
            Workspace::Opening => (
                WorkspacePhase::Opening,
                person.is_none_or(Person::ai_allowed),
                person.is_none_or(Person::admin),
            ),
            Workspace::Open { .. } => (
                WorkspacePhase::Open,
                person.is_none_or(Person::ai_allowed),
                person.is_none_or(Person::admin),
            ),
            Workspace::Failed(reason) => (
                WorkspacePhase::Failed {
                    reason: reason.clone(),
                },
                true,
                true,
            ),
            Workspace::Closed => (
                WorkspacePhase::Failed {
                    reason: "The workspace is closed.".to_string(),
                },
                true,
                true,
            ),
        };
        if self.is_preview() {
            ai_allowed = false;
        }
        let agent = self.agent();
        let offered = offers(&agent);
        let view = self.ais();
        let owner = person
            .map(Person::is_owner)
            .or_else(|| claims.map(|claims| claims.role == crate::pass::Role::Admin))
            .unwrap_or(!self.on_machine());
        let (step, failed, page) = {
            let setup = self.setup.lock().unwrap();
            if setup
                .agent
                .as_deref()
                .is_none_or(|for_agent| for_agent == agent)
            {
                let page = if setup.step == Some(SetupStep::SigningIn)
                    && self.page_on_another_computer
                    && owner
                {
                    setup.page.clone()
                } else {
                    None
                };
                (setup.step, setup.failed, page)
            } else {
                (None, None, None)
            }
        };
        let account = match person {
            Some(person) if self.on_machine() => person.stored_account(),
            Some(_) => self.sign_in.standing(),
            None => claims
                .map(standing_of_claims)
                .unwrap_or(AccountStanding::NotAsked),
        };
        Status {
            workspace,
            turns: person.map(Person::turns).unwrap_or_default(),
            ai: self.standing_of(&agent),
            ais: view.ais,
            chosen: Some(view.chosen),
            picked: view.picked,
            setup: AiSetup {
                can_install: offered.install,
                can_sign_in: offered.sign_in,
                step,
                failed,
                page,
            },
            ai_allowed,
            admin,
            account: Box::new(account),
            copy_problem: self.copy_problem.lock().unwrap().clone(),
        }
    }

    /// Where the server stands for the one person of its own computer.
    pub(crate) fn status(&self) -> Status {
        self.status_for(Some(&self.local), None)
    }

    /// Sets the AI up when Blank knows what is needed and can do it, and answers at once
    /// with where the server stands. The work itself runs on a thread of its own.
    pub(crate) fn set_up(self: &Arc<Self>) -> Status {
        let agent = self.agent();
        let known = self.standing_of(&agent);
        let offered = offers(&agent);
        let mut setup = self.setup.lock().unwrap();
        if setup.underway {
            drop(setup);
            return self.status();
        }
        let starts = match known.as_ref().map(|standing| standing.state) {
            Some(AiState::Ready) => false,
            Some(AiState::NotInstalled) => offered.install,
            Some(AiState::NotSignedIn) => offered.sign_in,
            Some(AiState::Unknown) | None => true,
        };
        if !starts {
            drop(setup);
            return self.status();
        }
        let step = match known.as_ref().map(|standing| standing.state) {
            Some(AiState::NotInstalled) => Some(SetupStep::Installing),
            Some(AiState::NotSignedIn) => Some(SetupStep::SigningIn),
            _ => None,
        };
        let stop = LookStop::new();
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        setup.underway = true;
        setup.agent = Some(agent.clone());
        setup.step = step;
        setup.failed = None;
        setup.page = None;
        setup.handback = None;
        setup.stop = stop.clone();
        setup.done = Some(Arc::clone(&done));
        drop(setup);
        self.tell_status();
        let answer = self.status();

        let shared = Arc::clone(self);
        let thread_done = done;
        let spawned = {
            let mut setup = self.setup.lock().unwrap();
            match std::thread::Builder::new()
                .name("blank-ai-setup".to_string())
                .spawn(move || {
                    shared.run_setup(agent, stop);
                    let (lock, cond) = &*thread_done;
                    *lock.lock().unwrap() = true;
                    cond.notify_all();
                }) {
                Ok(handle) => {
                    setup.handle = Some(handle);
                    Ok(())
                }
                Err(_) => {
                    setup.underway = false;
                    setup.step = None;
                    setup.done = None;
                    setup.handle = None;
                    Err(())
                }
            }
        };
        if spawned.is_err() {
            tracing::error!("the thread of the set-up could not be started");
            self.tell_status();
            return self.status();
        }
        answer
    }

    /// Stops a set-up that is under way, waits until its thread has ended, and answers with
    /// where the server stands. With none under way it changes nothing. Blocks, so it is
    /// not for a runtime's own threads.
    pub(crate) fn stop_set_up(&self) -> Status {
        let (stop, done, handle) = {
            let mut setup = self.setup.lock().unwrap();
            if !setup.underway {
                let handle = setup.handle.take();
                drop(setup);
                // A thread of a set-up that just ended is waited for too, so it is not
                // left behind when the server closes.
                if let Some(handle) = handle
                    && handle.join().is_err()
                {
                    tracing::error!("the thread of the last set-up broke down");
                }
                return self.status();
            }
            (setup.stop.clone(), setup.done.clone(), setup.handle.take())
        };
        stop.stop();
        let mut finished = true;
        if let Some(done) = done {
            let (lock, cond) = &*done;
            let guard = lock.lock().unwrap();
            let (guard, _) = cond
                .wait_timeout_while(guard, SETUP_STOP_WAIT, |finished| !*finished)
                .unwrap();
            finished = *guard;
            drop(guard);
        }
        if finished {
            if let Some(handle) = handle
                && handle.join().is_err()
            {
                tracing::error!("the thread of the set-up broke down");
            }
        } else {
            tracing::error!("the thread of the set-up did not end in time");
        }
        self.status()
    }

    /// Runs one set-up on a thread of its own: looks how the AI stands now, installs its
    /// program when it is not installed, starts its sign-in when nobody is signed in, and
    /// tells the app each change. `stop` tells it to give up.
    fn run_setup(self: Arc<Self>, agent: String, stop: LookStop) {
        let offered = offers(&agent);
        tracing::info!(agent = %agent, "setting the AI up started");
        let mut outcome = SetupOutcome::Through;

        'setup: {
            let Some(mut state) = self.look_for_setup(&agent, &stop) else {
                outcome = SetupOutcome::Stopped;
                break 'setup;
            };
            if state == AiState::NotInstalled && offered.install {
                self.set_step(Some(SetupStep::Installing));
                tracing::info!(
                    agent = %agent,
                    step = SetupStep::Installing.code(),
                    "a part of setting the AI up started"
                );
                let ended = blank_agent::install_until(&agent, None, &stop);
                tracing::info!(
                    agent = %agent,
                    step = SetupStep::Installing.code(),
                    ending = setup_end_code(ended),
                    "a part of setting the AI up ended"
                );
                if stopped_part(&stop, ended) {
                    outcome = SetupOutcome::Stopped;
                    break 'setup;
                }
                let Some(found) = self.look_for_setup(&agent, &stop) else {
                    outcome = SetupOutcome::Stopped;
                    break 'setup;
                };
                state = found;
                if state == AiState::NotInstalled {
                    outcome = SetupOutcome::Failed(FailedSetup {
                        step: SetupStep::Installing,
                        why: setup_failure(ended),
                    });
                    break 'setup;
                }
            }
            if state == AiState::NotSignedIn && offered.sign_in {
                self.set_step(Some(SetupStep::SigningIn));
                tracing::info!(
                    agent = %agent,
                    step = SetupStep::SigningIn.code(),
                    "a part of setting the AI up started"
                );
                let ended = if self.page_on_another_computer {
                    let handback = Handback::new(agent.clone(), {
                        let shared = Arc::clone(&self);
                        move |page| shared.set_setup_page(page)
                    });
                    {
                        let mut setup = self.setup.lock().unwrap();
                        setup.handback = Some(handback.clone());
                        setup.page = None;
                    }
                    let ended =
                        blank_agent::sign_in_until_with_page(&agent, None, &stop, &handback);
                    self.clear_setup_page();
                    ended
                } else {
                    blank_agent::sign_in_until(&agent, None, &stop)
                };
                tracing::info!(
                    agent = %agent,
                    step = SetupStep::SigningIn.code(),
                    ending = setup_end_code(ended),
                    "a part of setting the AI up ended"
                );
                if stopped_part(&stop, ended) {
                    outcome = SetupOutcome::Stopped;
                    break 'setup;
                }
                let Some(found) = self.look_for_setup(&agent, &stop) else {
                    outcome = SetupOutcome::Stopped;
                    break 'setup;
                };
                if found == AiState::NotSignedIn {
                    outcome = SetupOutcome::Failed(FailedSetup {
                        step: SetupStep::SigningIn,
                        why: setup_failure(ended),
                    });
                    break 'setup;
                }
            }
        }

        if stop.stopped() {
            outcome = SetupOutcome::Stopped;
        }
        let failed = match &outcome {
            SetupOutcome::Failed(failed) => Some(*failed),
            SetupOutcome::Through | SetupOutcome::Stopped => None,
        };
        self.finish_setup(&agent, failed);
        match outcome {
            SetupOutcome::Through => {
                tracing::info!(agent = %agent, how = "through", "setting the AI up ended")
            }
            SetupOutcome::Stopped => {
                tracing::info!(agent = %agent, how = "stopped", "setting the AI up ended")
            }
            SetupOutcome::Failed(failed) => tracing::info!(
                agent = %agent,
                how = "failed",
                step = failed.step.code(),
                why = failed.why.code(),
                "setting the AI up ended"
            ),
        }
    }

    /// Looks how `agent` stands with a look that begins now, and gives its state. `None`
    /// when `stop` says to give up or the look under way did not end in time.
    fn look_for_setup(&self, agent: &str, stop: &LookStop) -> Option<AiState> {
        if !self.look_fresh(agent, stop) {
            return None;
        }
        if stop.stopped() || self.look_stop.stopped() {
            return None;
        }
        self.standing_of(agent).map(|standing| standing.state)
    }

    /// Says which part of the set-up is under way, and tells the app when it changed.
    fn set_step(&self, step: Option<SetupStep>) {
        let changed = {
            let mut setup = self.setup.lock().unwrap();
            let changed = setup.step != step;
            setup.step = step;
            changed
        };
        if changed {
            self.tell_status();
        }
    }

    /// Keeps `page` as the sign-in page the app opens, when it changed, and tells the app.
    fn set_setup_page(&self, page: Option<SignInPage>) {
        let changed = {
            let mut setup = self.setup.lock().unwrap();
            if setup.page == page {
                false
            } else {
                setup.page = page;
                true
            }
        };
        if changed {
            self.tell_status();
        }
    }

    /// Forgets the sign-in page and its handback once the sign-in ended.
    fn clear_setup_page(&self) {
        let changed = {
            let mut setup = self.setup.lock().unwrap();
            let changed = setup.page.take().is_some();
            setup.handback = None;
            changed
        };
        if changed {
            self.tell_status();
        }
    }

    /// Hands the waiting AI's program what its browser came back with.
    pub(crate) fn ai_came_back(&self, target: &str) -> Result<(), Failure> {
        let handback = self.setup.lock().unwrap().handback.clone();
        let Some(handback) = handback else {
            return Err(ai_sign_in_failure());
        };
        handback.came_back(target).map_err(|_| ai_sign_in_failure())
    }

    /// Hands the waiting AI's program the code a person pasted.
    pub(crate) fn ai_code(&self, code: &str) -> Result<(), Failure> {
        let handback = self.setup.lock().unwrap().handback.clone();
        let Some(handback) = handback else {
            return Err(ai_sign_in_failure());
        };
        handback.code(code).map_err(|_| ai_sign_in_failure())
    }

    /// Ends the set-up with `failed` as what did not get through, and tells the app.
    fn finish_setup(&self, agent: &str, failed: Option<FailedSetup>) {
        let failed = if self.standing_ready(agent) {
            None
        } else {
            failed
        };
        {
            let mut setup = self.setup.lock().unwrap();
            setup.step = None;
            setup.failed = failed;
            setup.page = None;
            setup.handback = None;
            setup.underway = false;
        }
        self.tell_status();
    }

    /// Looks how every offered AI stands and keeps what it finds, chosen one first. Blocks,
    /// so it is not for a runtime's own threads. While a look is under way, this starts no
    /// second one.
    pub(crate) fn look(&self) {
        if !self.begin_look() {
            return;
        }
        for agent in self.look_order() {
            if self.look_stop.stopped() {
                break;
            }
            if let Some(found) = probe(&agent, &self.look_stop) {
                self.found(found);
            }
        }
        self.finish_look();
    }

    /// The offered AIs in the order to look at them: the chosen one first.
    fn look_order(&self) -> Vec<String> {
        let chosen = self.agent();
        let mut order = Vec::with_capacity(self.offered.len().max(1));
        order.push(chosen.clone());
        for agent in &self.offered {
            if agent != &chosen {
                order.push(agent.clone());
            }
        }
        order
    }

    /// Looks how `agent` stands with a look that begins after any look under way has
    /// ended, so that what it finds was read later. Gives false when `stop` says to give
    /// up, or when the look under way did not end in time. Blocks.
    fn look_fresh(&self, agent: &str, stop: &LookStop) -> bool {
        let deadline = Instant::now() + LOOK_FRESH_WAIT;
        let mut looking = self.looking.lock().unwrap();
        loop {
            if stop.stopped() || self.look_stop.stopped() {
                return false;
            }
            if !*looking {
                *looking = true;
                break;
            }
            let now = Instant::now();
            if now >= deadline {
                tracing::warn!("a look at how the AI stands did not end in time");
                return false;
            }
            let wait = (deadline - now).min(LOOK_WAIT_STEP);
            let (guard, _) = self.look_cond.wait_timeout(looking, wait).unwrap();
            looking = guard;
        }
        drop(looking);
        let found = probe(agent, stop);
        let stopped = stop.stopped() || self.look_stop.stopped();
        if let Some(found) = found {
            self.found(found);
        }
        self.finish_look();
        !stopped
    }

    /// Starts a look unless one is under way. True when this call starts one.
    fn begin_look(&self) -> bool {
        let mut looking = self.looking.lock().unwrap();
        if *looking {
            return false;
        }
        *looking = true;
        true
    }

    /// How many looks at how the offered AIs stand have finished.
    pub(crate) fn looks_done(&self) -> u64 {
        *self.looks.borrow()
    }

    /// Looks how the offered AIs stand when the app asks, chosen one first. While a look is
    /// under way, waits for that one instead of starting another. Blocks on a thread of its
    /// own, not a runtime's.
    pub(crate) async fn look_again(&self) {
        if !self.begin_look() {
            let mut finished = self.looks.subscribe();
            loop {
                let still = *self.looking.lock().unwrap();
                if !still {
                    break;
                }
                if finished.changed().await.is_err() {
                    break;
                }
            }
            return;
        }
        self.look_now().await;
    }

    /// Looks how the offered AIs stand when no look has finished since `since`: while
    /// another look is under way, waits for it instead. A look that ended after the work
    /// began already says how the AI stands.
    pub(crate) async fn look_after_work(&self, since: u64) {
        loop {
            let mut finished = self.looks.subscribe();
            let start = {
                let mut looking = self.looking.lock().unwrap();
                if *self.looks.borrow() > since {
                    return;
                }
                if *looking {
                    false
                } else {
                    *looking = true;
                    true
                }
            };
            if start {
                self.look_now().await;
                return;
            }
            if finished.changed().await.is_err() {
                return;
            }
        }
    }

    /// Looks how the offered AIs stand, chosen one first, and lets waiters know it ended.
    async fn look_now(&self) {
        let stop = self.look_stop.clone();
        for agent in self.look_order() {
            if stop.stopped() {
                break;
            }
            let probe_agent = agent.clone();
            let probe_stop = stop.clone();
            let looked =
                tokio::task::spawn_blocking(move || probe(&probe_agent, &probe_stop)).await;
            match looked {
                Ok(Some(found)) => self.found(found),
                Ok(None) => {}
                Err(_) if self.look_stop.stopped() => {}
                Err(_) => self.found(unknown_standing(&agent)),
            }
        }
        self.finish_look();
    }

    /// Lets anyone waiting for the look under way know it is over.
    fn finish_look(&self) {
        {
            let mut looking = self.looking.lock().unwrap();
            self.looks.send_modify(|count| *count += 1);
            *looking = false;
        }
        self.look_cond.notify_all();
    }

    /// Tells a look at how the AI stands to give up, so that it ends the program it
    /// started and changes nothing.
    pub(crate) fn stop_looking(&self) {
        self.look_stop.stop();
    }

    /// Keeps how the AI stands, logs one line about it and tells the app when it changed.
    /// A look that finds the AI ready clears what the last set-up did not get through.
    pub(crate) fn found(&self, standing: AiStanding) {
        let ready = standing.state == AiState::Ready;
        let adapter = standing.adapter.clone();
        let state = standing.state;
        tracing::info!(
            agent = %adapter,
            state = state.code(),
            "how the AI stands"
        );
        let changed = {
            let mut ais = self.ais.lock().unwrap();
            let changed = ais.get(&adapter) != Some(&standing);
            ais.insert(adapter.clone(), standing);
            changed
        };
        let cleared = if ready && adapter == self.agent() {
            let mut setup = self.setup.lock().unwrap();
            setup.failed.take().is_some()
        } else {
            false
        };
        if changed || cleared {
            self.tell_status();
        }
    }

    /// The database, once the workspace is open.
    pub(crate) fn database(&self) -> Option<Database> {
        if !self.on_machine()
            && let Some(db) = self.local.database()
        {
            return Some(db);
        }
        match &*self.workspace.read().unwrap() {
            Workspace::Open { db } => Some(db.clone()),
            _ => None,
        }
    }

    /// Tells one person's windows where the server stands for them.
    pub(crate) fn tell_person(&self, person: &Person) {
        person.tell(Notice::Status(Box::new(
            self.status_for(Some(person), None),
        )));
    }

    /// Tells every person's windows where the server stands now.
    pub(crate) fn tell_status(&self) {
        for person in self.live_people() {
            self.tell_person(&person);
        }
    }

    /// The parts of people who have a window open now.
    pub(crate) fn live_people(&self) -> Vec<Arc<Person>> {
        if !self.on_machine() {
            return if self.local.revoked() {
                Vec::new()
            } else {
                vec![self.local.clone()]
            };
        }
        let mut people = self.people.lock().unwrap();
        people.retain(|_, weak| weak.strong_count() > 0);
        people
            .values()
            .filter_map(Weak::upgrade)
            .filter(|person| !person.revoked())
            .collect()
    }

    /// The part of the person with this login, made when there is none yet. On a machine
    /// `db` can be the handle that already works as them, and `account` what their pass
    /// says. While the workspace is not open there is no part.
    pub(crate) async fn person_for(
        &self,
        login: &str,
        account: Option<AccountStanding>,
        db: Option<Database>,
    ) -> anyhow::Result<Arc<Person>> {
        if !self.on_machine() {
            return Ok(self.local.clone());
        }
        let _one = self.person_lock.lock().await;
        if let Some(person) = self
            .people
            .lock()
            .unwrap()
            .get(login)
            .and_then(Weak::upgrade)
            .filter(|person| !person.revoked())
        {
            if let Some(account) = account
                && person.set_account(account)
            {
                self.tell_person(&person);
            }
            return Ok(person);
        }
        let root = self.database().context("the workspace is not open")?;
        let db = match db {
            Some(db) => db,
            None => root.open_person(login).await?,
        };
        let standings = root.standings(&[login.to_string()]).await?;
        let standing = standings.first().context("the login is not in Postgres")?;
        anyhow::ensure!(standing.can_login, "{login} may not log in");
        let turns = db.turns(KEPT_TURNS).await?;
        let person = Arc::new(Person::new(login, login == "admin"));
        person.set_database(db);
        person.set_flags(standing.ai_allowed, standing.admin);
        person.replace_turns(turns);
        person.set_account(account.unwrap_or(AccountStanding::SignedIn {
            email: None,
            name: None,
        }));
        self.people
            .lock()
            .unwrap()
            .insert(login.to_string(), Arc::downgrade(&person));
        Ok(person)
    }

    /// Asks Postgres again, for everybody with a part together, whether they may still log
    /// in, ask the AI and act as the admin. Tells those whose standing changed, and turns
    /// away those who may no longer log in.
    pub(crate) async fn recheck_people(&self) {
        let people = self.live_people();
        if people.is_empty() {
            return;
        }
        let Some(db) = self.database() else {
            return;
        };
        let logins: Vec<String> = people
            .iter()
            .map(|person| person.login().to_string())
            .collect();
        let standings = match db.standings(&logins).await {
            Ok(standings) => standings,
            Err(error) => {
                tracing::warn!(reason = %format!("{error:#}"), "could not ask how people stand");
                return;
            }
        };
        for person in people {
            let Some(standing) = standings.iter().find(|known| known.login == person.login())
            else {
                self.revoke(&person);
                continue;
            };
            if !standing.can_login {
                self.revoke(&person);
                continue;
            }
            if person.set_flags(standing.ai_allowed, standing.admin) {
                self.tell_person(&person);
            }
        }
    }

    /// Turns one person away and lets go of their part, so their lines close and new lines
    /// open a part anew.
    fn revoke(&self, person: &Person) {
        person.revoke();
        if self.on_machine() {
            let mut people = self.people.lock().unwrap();
            if people
                .get(person.login())
                .and_then(Weak::upgrade)
                .is_some_and(|known| std::ptr::eq(Arc::as_ptr(&known), person))
            {
                people.remove(person.login());
            }
        }
    }

    /// Tells the worker that runs the turns something. Once it is gone, nobody hears it.
    pub(crate) fn nudge(&self, nudge: Nudge) {
        let _ = self.nudges.send(nudge);
    }

    /// Makes a pass to Blank's tools for one session working for `login` with the AI named
    /// `agent`, and gives the secret the session shows. The pass stands for no turn yet.
    pub(crate) fn open_tools_for(&self, login: &str, agent: &str) -> String {
        let secret = tools_secret();
        self.tool_passes.lock().unwrap().push(ToolPass {
            secret: secret.clone(),
            login: login.to_string(),
            agent: agent.to_string(),
            turn: None,
            reading: None,
            chat: None,
        });
        secret
    }

    /// Makes a pass to Blank's tools for the reading of one chat, as `login`.
    pub(crate) fn open_chat_tools(&self, login: &str, agent: &str, chat: OneChat) -> String {
        let secret = tools_secret();
        self.tool_passes.lock().unwrap().push(ToolPass {
            secret: secret.clone(),
            login: login.to_string(),
            agent: agent.to_string(),
            turn: None,
            reading: None,
            chat: Some(chat),
        });
        secret
    }

    /// The chat that a session reads, when its pass is for that.
    pub(crate) fn chat_of_tools(&self, shown: &str) -> Option<OneChat> {
        let passes = self.tool_passes.lock().unwrap();
        let mut passes = passes.iter();
        let pass = passes.find(|pass| same(shown.as_bytes(), pass.secret.as_bytes()))?;
        pass.chat.clone()
    }

    /// What the session that shows this pass was opened for.
    pub(crate) fn opened_for(&self, shown: &str) -> OpenFor {
        if self.reading_of_tools(shown).is_some() {
            OpenFor::Thread
        } else if self.chat_of_tools(shown).is_some() {
            OpenFor::Chat
        } else {
            OpenFor::Requests { whatsapp: true }
        }
    }

    /// Makes a pass to Blank's tools for one reading of `thread` in `login`'s mailbox.
    pub(crate) fn open_reading_tools(
        &self,
        login: &str,
        agent: &str,
        thread_id: i64,
        fingerprints: Vec<String>,
    ) -> ReadingPass {
        let secret = tools_secret();
        let info = ReadingPassInfo {
            person: login.to_string(),
            thread_id,
            fingerprints,
            state: Arc::new(Mutex::new(ReadingToolState {
                outcome: ReadingOutcome::Open,
                tell: Vec::new(),
            })),
        };
        self.tool_passes.lock().unwrap().push(ToolPass {
            secret: secret.clone(),
            login: login.to_string(),
            agent: agent.to_string(),
            turn: None,
            reading: Some(info.clone()),
            chat: None,
        });
        ReadingPass { secret, info }
    }

    /// What a reading's pass to the tools carries, when the pass belongs to a reading.
    pub(crate) fn reading_of_tools(&self, shown: &str) -> Option<ReadingPassInfo> {
        self.tool_passes
            .lock()
            .unwrap()
            .iter()
            .find(|pass| same(shown.as_bytes(), pass.secret.as_bytes()))
            .and_then(|pass| pass.reading.clone())
    }

    /// Where a session with an AI reaches Blank's tools, once the server listens.
    pub(crate) fn tools_url(&self) -> Option<String> {
        self.tools_url.lock().unwrap().clone()
    }

    /// Keeps where a session with an AI reaches Blank's tools.
    pub(crate) fn set_tools_url(&self, url: String) {
        *self.tools_url.lock().unwrap() = Some(url);
    }

    /// The audit log's name for the AI that holds this pass to Blank's tools.
    pub(crate) fn actor_of_tools(&self, shown: &str) -> Option<String> {
        self.tool_passes
            .lock()
            .unwrap()
            .iter()
            .find(|pass| same(shown.as_bytes(), pass.secret.as_bytes()))
            .map(|pass| format!("ai:{}", pass.agent))
    }

    /// The login the session showing this pass works for.
    pub(crate) fn login_of_tools(&self, shown: &str) -> Option<String> {
        self.tool_passes
            .lock()
            .unwrap()
            .iter()
            .find(|pass| same(shown.as_bytes(), pass.secret.as_bytes()))
            .map(|pass| pass.login.clone())
    }

    /// Takes a session's pass away.
    pub(crate) fn close_tools(&self, secret: &str) {
        self.tool_passes
            .lock()
            .unwrap()
            .retain(|pass| pass.secret != secret);
    }

    /// Says which turn the session with this pass works on now, or with `None` that it
    /// works on none.
    pub(crate) fn tools_turn(&self, secret: &str, turn: Option<i64>) {
        let mut passes = self.tool_passes.lock().unwrap();
        if let Some(pass) = passes.iter_mut().find(|pass| pass.secret == secret) {
            pass.turn = turn;
        }
    }

    /// Whether `shown` is a pass to Blank's tools that a session holds.
    pub(crate) fn opens_tools(&self, shown: &str) -> bool {
        self.tool_passes
            .lock()
            .unwrap()
            .iter()
            .any(|pass| same(shown.as_bytes(), pass.secret.as_bytes()))
    }

    /// The turn that the session showing this pass works on. `None` when it works on none,
    /// and when nobody holds such a pass.
    pub(crate) fn turn_of_tools(&self, shown: &str) -> Option<i64> {
        self.tool_passes
            .lock()
            .unwrap()
            .iter()
            .find(|pass| same(shown.as_bytes(), pass.secret.as_bytes()))
            .and_then(|pass| pass.turn)
    }

    /// Remembers the day the app is told, so that a later one can be noticed.
    pub(crate) fn told_day(&self, day: &str) {
        *self.day.lock().unwrap() = Some(day.to_string());
    }

    /// Whether `day` is another day than the one the app was last told. False while it was
    /// told none: only a day that is shown can be out of date.
    pub(crate) fn is_new_day(&self, day: &str) -> bool {
        self.day
            .lock()
            .unwrap()
            .as_deref()
            .is_some_and(|told| told != day)
    }

    /// Says something to every connection. With none, nobody hears it.
    pub(crate) fn tell(&self, notice: Notice) {
        if notice == Notice::Changed {
            self.whatsapp.catalog.wake();
        }
        for person in self.live_people() {
            person.tell(notice.clone());
        }
    }

    /// Stops every person's mail fetch and the reading worker.
    pub(crate) fn stop_mail(&self) {
        self.mail.stop_all();
        self.mail_readings.stop();
    }

    /// Watches for the workspace opening, failing or closing.
    pub(crate) fn workspace_watch(&self) -> watch::Receiver<u64> {
        self.workspace_wake.subscribe()
    }

    /// Wakes lines that wait for the workspace to open, fail or close.
    fn wake_workspace(&self) {
        self.workspace_wake.send_modify(|turn| *turn += 1);
    }

    /// Stops the database. Blocks for about a second, and is not for the runtime's threads.
    pub(crate) fn close(&self) {
        self.stop_mail();
        self.end_file_turns();
        let workspace = std::mem::replace(&mut *self.workspace.write().unwrap(), Workspace::Closed);
        self.wake_workspace();
        if let Workspace::Open { db } = workspace {
            match db.stop() {
                Ok(()) => tracing::info!("the workspace is closed"),
                Err(error) => {
                    tracing::error!(reason = %format!("{error:#}"), "the workspace did not close cleanly")
                }
            }
        }
    }
}

/// The file the chosen AI is kept in, in the workspace's folder.
const CHOSEN_FILE: &str = "ai.json";

/// Reads the chosen AI kept in `folder`, if one is.
fn read_chosen(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(folder.join(CHOSEN_FILE)).ok()?;
    serde_json::from_str::<String>(&text)
        .ok()
        .filter(|name| !name.is_empty())
}

/// Keeps `adapter` as the chosen AI in `folder`, replacing any earlier one whole.
fn write_chosen(folder: &Path, adapter: &str) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(adapter).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(folder)?;
    let path = folder.join(CHOSEN_FILE);
    let temp = folder.join(format!(".{CHOSEN_FILE}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    std::fs::write(&temp, &bytes)?;
    std::fs::rename(&temp, &path)
}

/// How signing in stands for the person a pass names.
pub(crate) fn standing_of_claims(claims: &Claims) -> AccountStanding {
    AccountStanding::SignedIn {
        email: Some(claims.email.clone()),
        name: claims.name.clone(),
    }
}

/// The failure when the AI's sign-in did not take what was handed back.
fn ai_sign_in_failure() -> Failure {
    Failure::new(
        code::FAILED,
        "The AI's sign-in did not take that.".to_string(),
    )
}

/// The failure for a sign-in call when this server asks for no sign-in.
fn no_sign_in() -> Failure {
    Failure::new(code::FAILED, "This server asks for no sign-in.".to_string())
}

/// How a part of a set-up ended, as a fixed word for logs.
fn setup_end_code(ended: SetupEnd) -> &'static str {
    match ended {
        SetupEnd::Done => "done",
        SetupEnd::Stopped => "stopped",
        SetupEnd::NotStarted => "not_started",
        SetupEnd::Failed => "failed",
        SetupEnd::TookTooLong => "took_too_long",
    }
}

/// Why a part of a set-up did not get through, when the AI still stands as before.
fn setup_failure(ended: SetupEnd) -> SetupFailure {
    match ended {
        SetupEnd::NotStarted => SetupFailure::NotStarted,
        SetupEnd::TookTooLong => SetupFailure::TookTooLong,
        SetupEnd::Done | SetupEnd::Failed | SetupEnd::Stopped => SetupFailure::Failed,
    }
}

/// Whether a part of a set-up ended because it was told to give up.
fn stopped_part(stop: &LookStop, ended: SetupEnd) -> bool {
    stop.stopped() || ended == SetupEnd::Stopped
}

/// Asks the adapter named `agent` how its AI stands. A name this copy of Blank cannot run
/// stands as unknown, with the adapter's name as the AI's name. Gives `None` when `stop`
/// tells the look to give up.
pub(crate) fn probe(agent: &str, stop: &LookStop) -> Option<AiStanding> {
    let found = blank_agent::standing_until(agent, None, stop);
    if stop.stopped() {
        return None;
    }
    Some(found.unwrap_or_else(|| unknown_standing(agent)))
}

/// How an AI whose standing is not known stands: unknown, named by its adapter.
fn unknown_standing(agent: &str) -> AiStanding {
    AiStanding {
        adapter: agent.to_string(),
        name: agent.to_string(),
        state: AiState::Unknown,
        version: None,
        sign_in: None,
        setup_page: None,
    }
}

/// How far along a turn is: it waits, it runs, it is over.
pub(crate) fn rank(state: TurnState) -> u8 {
    match state {
        TurnState::Queued => 0,
        TurnState::Running => 1,
        TurnState::Completed | TurnState::Stopped | TurnState::Failed => 2,
    }
}

/// A fresh secret a session shows to reach Blank's tools.
fn tools_secret() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

/// Compares two secrets without stopping at the first byte that differs.
pub(crate) fn same(shown: &[u8], secret: &[u8]) -> bool {
    shown.len() == secret.len()
        && shown
            .iter()
            .zip(secret)
            .fold(0u8, |differs, (a, b)| differs | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_opens_the_tools_for_its_own_session_and_turn() {
        let (nudges, _nudged) = mpsc::unbounded_channel();
        let shared = Shared::new(
            "the-apps-own-secret".to_string(),
            Some("scripted".to_string()),
            None,
            nudges,
            None,
            None,
            false,
        );
        let first = shared.open_tools_for("admin", blank_agent::SCRIPTED);
        let second = shared.open_tools_for("admin", blank_agent::SCRIPTED);
        assert!(first != second && first.len() == 32);
        // The app's secret is no pass, and a pass does not let in as the app.
        assert!(!shared.opens_tools("the-apps-own-secret") && !shared.lets_in(&first));
        assert!(shared.opens_tools(&first) && shared.opens_tools(&second));

        // A pass stands for the turn its session works on, and for none between turns.
        assert_eq!(shared.turn_of_tools(&first), None);
        shared.tools_turn(&first, Some(7));
        assert_eq!(shared.turn_of_tools(&first), Some(7));
        assert_eq!(shared.turn_of_tools(&second), None);
        shared.tools_turn(&first, None);
        assert_eq!(shared.turn_of_tools(&first), None);

        // A pass that was taken away opens nothing.
        shared.tools_turn(&first, Some(8));
        shared.close_tools(&first);
        assert!(!shared.opens_tools(&first) && shared.opens_tools(&second));
        assert_eq!(shared.turn_of_tools(&first), None);
    }

    #[test]
    fn a_look_that_finds_the_ai_ready_forgets_a_failed_set_up() {
        let (nudges, _nudged) = mpsc::unbounded_channel();
        let shared = Shared::new(
            "the-apps-own-secret".to_string(),
            Some(blank_agent::SCRIPTED.to_string()),
            None,
            nudges,
            None,
            None,
            false,
        );
        let failed = FailedSetup {
            step: SetupStep::SigningIn,
            why: SetupFailure::Failed,
        };
        shared.setup.lock().unwrap().failed = Some(failed);
        let mut standing = AiStanding {
            adapter: blank_agent::SCRIPTED.to_string(),
            name: "Stand-in".to_string(),
            state: AiState::NotSignedIn,
            version: None,
            sign_in: None,
            setup_page: None,
        };
        shared.found(standing.clone());
        assert_eq!(shared.status().setup.failed, Some(failed));
        standing.state = AiState::Ready;
        shared.found(standing);
        assert_eq!(shared.status().setup.failed, None);
    }

    #[test]
    fn a_turn_is_quiet_after_three_minutes_with_no_tool_call_open() {
        let last = Instant::now();
        assert!(!is_quiet(last, last + Duration::from_secs(179), 0));
        assert!(is_quiet(last, last + Duration::from_secs(180), 0));
        assert!(!is_quiet(last, last + Duration::from_secs(181), 1));
    }
}
