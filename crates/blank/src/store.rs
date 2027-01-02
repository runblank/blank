//! The workspace as the windows see it. The app's own Blank server holds it, and the store
//! asks the server.

use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use blank_client::{
    Account, Broken, Catcher, CloudError, CloudPasses, Connection, GiveUp, KEPT_FILE, KeptAccount,
    Line, LocalServer, Me, Notices, PageCatcher, Reason, Restarts, Role, Service, Setup,
    SignInService, Update, Waits, Workspace, WorkspaceState, open_in_browser,
};
use blank_core::ListLook;
use blank_core::ListQuery;
use blank_core::{
    APP_ID, AiSetup, AiStanding, AiState, BoardPage, CalendarPage, ItemState, ListPage,
    ListSummary, PageSummary, Sheet, SheetRef, SignInPage, TimelinePage, TodayItem, Turn,
    TurnState,
};
use blank_core::{Json, Origin, RowRef};
use blank_protocol::{
    AccountStanding, AiBack, AiCode, AiPick, Ask, Asked, BoardColumnMore, BoardColumnShowing,
    BoardOf, CalendarDayMore, CalendarDayShowing, CalendarOf, ContextItem, Decided, Decision,
    Failure, Halt, Lists, LookSize, Nothing, Notice, PictureAnswer, PictureAsked, RowsOf,
    SetupPreview, SignInCode, SignInRedirect, Status, TimelineOf, TodayRows, WorkspacePhase, call,
    code,
};
use blank_protocol::{Act, Values, ValuesOf};
use blank_protocol::{ChangeRef, Changed, HandChange, Options, OptionsOf, RowOf, RowValues};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, Task};
use rand::{RngExt, distr::Alphanumeric};

use blank_core::Page;
use blank_protocol::whatsapp::WhatsAppNews;
use blank_protocol::{PageRef, Pages};
use blank_theme::ActiveTheme;

use crate::cloud::{
    self, CloudNotice, CloudOpening, CloudState, CloudWorkspace, EndedReason, Home, NoticedPasses,
    PassNote,
};
use crate::restore::CopyProblem;
use crate::sign_in::{SignInProblem, SignInScreen};
use crate::whatsapp::write::drafts::Drafts;

/// How many rows of a list a window reads at once.
pub const LIST_ROWS: u32 = 500;

/// How long quitting waits for a server that is still starting.
const STARTING_WAIT: Duration = Duration::from_secs(5);

/// How long a conversation may rest after its last request before the next request starts a
/// new one.
const CONVERSATION_REST: Duration = Duration::from_secs(30 * 60);

/// What the window says when the server went away while the app was running.
const SERVER_GONE: &str = "Blank stopped working in the background. Quit Blank and open it again.";

/// What the bar says when there is no server to send a request to.
pub(crate) const NOT_CONNECTED: &str = "Blank is not connected to its workspace.";

/// What the bar says when a call needs the machine and the line to it is down.
pub(crate) const RECONNECTING: &str = "Blank is reconnecting. Try again in a moment.";

/// What the store tells a window about a request it sent for the AI.
pub enum StoreEvent {
    /// The request could not be sent, or the server refused it. The words say why.
    Refused {
        /// The id the window knows the request by.
        request: String,
        /// The sentence to show the person.
        reason: String,
    },
    /// The request became a turn, and how its work goes has changed.
    Turn {
        /// The id the window knows the request by.
        request: String,
        /// The turn as the server last told it.
        turn: Turn,
    },
    /// The connection to the server closed while the request was under way.
    Lost {
        /// The id the window knows the request by.
        request: String,
    },
    /// What the workspace holds may have changed.
    Changed,
    /// An action that has a time started, moved on, ended or got another time.
    Scheduled,
    /// Something in WhatsApp changed. Says which parts to read again.
    WhatsApp(WhatsAppNews),
    /// Something that was sent before was refused, and nobody looks at where it was written
    /// any more. The words say why.
    NotDone(String),
    /// This many Cloud changes were put into Downloads when Cloud was left.
    FilesInDownloads { count: usize },
    /// Opening a copy of a business in place of the workspace ended, or why it did not.
    CopyOpened {
        /// `Ok` when the copy is open here now, or the problem that stopped it.
        result: Result<(), CopyProblem>,
    },
}

/// Where opening the workspace stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Opening,
    /// The server ended unexpectedly and Blank is starting it again.
    Restarting,
    Open,
    /// It could not be opened. The text says why.
    Failed(String),
}

/// The step of the first run a workspace is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstRunStep {
    /// Connect the AI.
    Connect,
    /// Describe the business.
    Describe,
    /// The AI is building the workspace.
    Build,
    /// Approve what the AI prepared.
    Ready,
}

/// The app's own server once it runs, and the connection to it.
struct Started {
    server: LocalServer,
    link: Connection,
    notices: Notices,
}

/// What is needed to stop a store's server off the window's thread.
pub(crate) struct StoreCloser {
    /// The server once it runs.
    server: Option<LocalServer>,
    /// A start that is still on its way, when the server does not run yet.
    starting: Option<mpsc::Receiver<anyhow::Result<Started>>>,
}

impl StoreCloser {
    /// Stops the server, waiting for one still starting. Blocks.
    pub(crate) fn stop(mut self) {
        let mut server = self.server.take();
        if let Some(starting) = self.starting.take() {
            match starting.recv_timeout(STARTING_WAIT) {
                Ok(Ok(Started {
                    server: started,
                    link,
                    notices,
                })) => {
                    drop(link);
                    drop(notices);
                    if server.is_none() {
                        server = Some(started);
                    }
                }
                Ok(Err(error)) => {
                    tracing::warn!(
                        reason = %format!("{error:#}"),
                        "the Blank server could not be started before it was closed"
                    );
                }
                Err(_) => {
                    tracing::warn!(
                        "the Blank server did not start in time to be closed; it stops on its own"
                    );
                }
            }
        }
        if let Some(mut server) = server
            && !server.stop()
        {
            tracing::error!("the Blank server did not stop by itself");
        }
    }
}

/// The conversation the window keeps its requests in.
#[derive(Clone, Debug)]
struct Conversation {
    /// The server's number for the conversation.
    thread: i64,
    /// The AI the conversation was started with, by the name of its adapter.
    agent: Option<String>,
    /// When the last request was sent or ended.
    at: Instant,
}

/// A request this store sent, as the window that sent it knows it.
struct Follow {
    /// The id the window knows the request by.
    request: String,
    /// The turn the request became, once the server said.
    turn: Option<i64>,
    /// The last state of that turn already told to the window.
    told: Option<Turn>,
    /// Whether the window asked for the turn to be stopped.
    asked_to_stop: bool,
    /// The AI the window was using when it sent the request.
    agent: Option<String>,
}

/// An attempt to sign in through the browser that is under way.
struct SignInAttempt {
    /// Ends the catcher's wait early. `None` until the catcher listens.
    give_up: Option<GiveUp>,
    /// The sign-in page's address, once the server has answered. It has no `Debug`, so that
    /// the address is never printed by accident.
    url: Option<String>,
    /// The task carrying the attempt out. Dropping it stops following the attempt.
    task: Task<()>,
}

/// What the windows show of the workspace, and the server it is read from.
pub struct Store {
    /// The app's own server. It runs until the store closes.
    server: Option<LocalServer>,
    /// The connection to the server, once there is one.
    pub(crate) link: Option<Connection>,
    /// Where the server arrives while it is still starting, or starting again.
    starting: Option<mpsc::Receiver<anyhow::Result<Started>>>,
    /// Whether the server has the workspace open, so that it can be asked about it.
    ready: bool,
    /// Whether the workspace folder held no database before this start of the app.
    fresh: bool,
    phase: Phase,
    pub(crate) lists: Vec<ListSummary>,
    pub(crate) pages: Vec<PageSummary>,
    /// Whether this person may move lists and pages in the sidebar.
    pub(crate) may_arrange: bool,
    /// How many actions have a time and wait for it, or run.
    pub(crate) scheduled: u64,
    today: Vec<TodayItem>,
    /// The day as Today's title says it. `None` until it has been read.
    day: Option<String>,
    /// The day as `YYYY-MM-DD`, the workspace's own day. `None` until it has been read.
    date: Option<String>,
    /// The name of the workspace's time zone. `None` until it has been read.
    time_zone: Option<String>,
    /// How the AI stands, as the server last said. `None` until the server has said.
    ai: Option<AiStanding>,
    /// Every offered AI with how it stands, as the server last said.
    ais: Vec<AiStanding>,
    /// The chosen AI's adapter name, as the server last said.
    chosen: Option<String>,
    /// Whether a person picked the chosen AI yet, as the server last said.
    picked: bool,
    /// How setting the AI up stands, as the server last said.
    setup: AiSetup,
    /// Whether this app asked for the AI set-up under way, so it opens its sign-in page.
    asked_set_up: bool,
    /// Whether the set-up under way ever showed a step, so its end can be noticed.
    set_up_stepped: bool,
    /// The sign-in page this app follows now, when it follows one.
    followed_page: Option<SignInPage>,
    /// Stops the catcher on the sign-in page's port when the page ends.
    page_catcher: Option<GiveUp>,
    /// The ask that waits for the browser and hands what came back to the server.
    page_task: Option<Task<()>>,
    /// Whether the AI's sign-in page waits for a pasted code.
    code_needed: bool,
    /// Whether a pasted code is on its way to the server.
    code_sending: bool,
    /// Whether a pasted code was sent for this page.
    code_sent: bool,
    /// Whether the sign-in page's port is taken and there is no other page to open.
    page_blocked: bool,
    /// Whether the person using Blank may ask the AI, as the server last said. True until
    /// it says otherwise.
    ai_allowed: bool,
    /// Whether the person using Blank is the workspace's admin, as the server last said.
    /// True until it says otherwise.
    admin: bool,
    /// How the person's mailbox stands, as the server last said.
    pub(crate) mail_state: crate::store_mail::MailState,
    /// What the store holds of WhatsApp.
    pub(crate) whatsapp_state: crate::store_whatsapp::WhatsAppState,
    pub(crate) today_reading: crate::store_scheduled::TodayReading,
    /// How signing in to Blank stands, as the server last said. Missing reads as not asked.
    pub(crate) account: AccountStanding,
    /// The attempt to sign in that is under way.
    sign_in_attempt: Option<SignInAttempt>,
    /// Why this store's own last attempt did not get through, when one did not.
    sign_in_problem: Option<SignInProblem>,
    /// Whether the sign-in screen leaves its last failure line out after Cancel.
    sign_in_muted: bool,
    /// The ask to sign out that is under way. Dropping it stops waiting for its answer.
    signing_out: Option<Task<()>>,
    /// The read that is under way. Dropping it stops waiting for its answer.
    reading: Option<Task<()>>,
    /// The look at how the AI stands that is under way. Dropping it stops waiting for its
    /// answer.
    looking: Option<Task<()>>,
    /// The ask to pick an AI that is under way. Dropping it stops waiting for its answer.
    picking_ai: Option<Task<()>>,
    /// The ask to set the AI up that is under way. Dropping it stops waiting for its answer.
    setting_up: Option<Task<()>>,
    /// The ask to stop setting the AI up that is under way. Dropping it stops waiting for
    /// its answer.
    stopping_set_up: Option<Task<()>>,
    /// How many decisions are being carried out.
    writes: usize,
    /// The ask to approve every waiting row that is under way. Dropping it stops waiting for
    /// its answers.
    approving_all: Option<Task<()>>,
    /// The turns the server last told of, oldest first.
    turns: Vec<Turn>,
    /// The requests the windows sent that are still under way.
    following: Vec<Follow>,
    /// The request sent from the Ready screen while it runs, which keeps that screen.
    changing_setup: Option<String>,
    /// Whether this store opens a throwaway setup preview workspace.
    preview: bool,
    /// The conversation the window's requests go on in, while it is still fresh.
    conversation: Option<Conversation>,
    /// The times the server was started again after it ended unexpectedly.
    restarts: Restarts,
    /// Which server connection the store follows, so that news from an earlier one is passed
    /// over once the server starts again.
    generation: u64,
    /// The folder the workspace and cloud.json live in, when one is known.
    folder: Option<PathBuf>,
    /// What the app's own server is started with, both at first and when it is started again.
    server_setup: Setup,
    /// Where this computer opens its business with Cloud and the answers it last got.
    pub(crate) cloud: CloudState,
    /// What the Settings view knows about a business on Cloud.
    pub(crate) cloud_settings: crate::settings_cloud::CloudStore,
    /// What the store knows about moving this business to Cloud.
    pub(crate) moving_up: crate::moving_up::MovingUp,
    /// Whether a copy of a business is being opened at the next start of the server.
    opening_copy: bool,
    /// Counts changes of the business the windows show.
    world: u64,
    /// Watches for the server's child ending without having been asked to stop. Stops when
    /// the store closes.
    _watching: Option<Task<()>>,
    /// Takes what the server says unasked. Stops when the store closes.
    _hearing: Option<Task<()>>,
}

/// What [`Store::whose`] begins with for the workspace on this computer.
pub(crate) const HERE: &str = "here";

/// The one store every window of the app shares.
struct SharedStore(Entity<Store>);

impl Global for SharedStore {}

impl EventEmitter<StoreEvent> for Store {}

impl Store {
    /// Starts the app's own server on the workspace in `state_dir`, or on the normal one, and
    /// returns at once.
    pub fn open(state_dir: Option<PathBuf>, cx: &mut App) -> Entity<Store> {
        Store::open_with(state_dir, None, None, None, cx)
    }

    /// Opens a throwaway setup preview workspace on `plan` in `folder`, and returns at once.
    /// It never has a first run, never opens Cloud and asks no prices.
    pub fn open_preview(plan: SetupPreview, folder: PathBuf, cx: &mut App) -> Entity<Store> {
        let setup = Setup {
            state_dir: Some(folder.clone()),
            preview: Some(plan),
            ..Setup::default()
        };
        cx.new(|cx| {
            let mut store = Store {
                folder: Some(folder),
                server_setup: setup,
                preview: true,
                ..Store::empty(Phase::Opening)
            };
            store.cloud.home = Home::Local;
            store.begin_local(cx);
            store
        })
    }

    /// Whether this store opens a throwaway setup preview workspace.
    pub fn is_preview(&self) -> bool {
        self.preview
    }

    /// Starts the app's own server on the workspace in `state_dir`, or on the normal one,
    /// with the AI named `agent`, or the server's default when `None`, and returns at once.
    pub fn open_with_agent(
        state_dir: Option<PathBuf>,
        agent: Option<String>,
        cx: &mut App,
    ) -> Entity<Store> {
        Store::open_with(state_dir, agent, None, None, cx)
    }

    /// Starts the app's own server on the workspace in `state_dir`, or on the normal one,
    /// with the AIs named `offered` to choose from, or the normal ones when `None`, and
    /// returns at once.
    pub fn open_with_offered(
        state_dir: Option<PathBuf>,
        offered: Option<Vec<String>>,
        cx: &mut App,
    ) -> Entity<Store> {
        Store::open_with(state_dir, None, offered, None, cx)
    }

    /// Starts the app's own server on the workspace in `state_dir`, or on the normal one,
    /// with the AIs named `offered` to choose from, or the normal ones when `None`, the AI
    /// named `agent` as the only one offered when `Some`, and the sign-in service `sign_in`,
    /// or no sign-in when `None`, and returns at once.
    fn open_with(
        state_dir: Option<PathBuf>,
        agent: Option<String>,
        offered: Option<Vec<String>>,
        sign_in: Option<SignInService>,
        cx: &mut App,
    ) -> Entity<Store> {
        let fresh = workspace_is_new(state_dir.as_ref());
        let folder = state_dir.clone().or_else(state_folder);
        let home = folder
            .as_ref()
            .map(|folder| cloud::read(folder))
            .unwrap_or(Home::Local);
        let setup = Setup {
            state_dir,
            agent,
            offered,
            sign_in,
            ..Setup::default()
        };
        cx.new(|cx| {
            let mut store = Store {
                folder,
                server_setup: setup,
                fresh,
                ..Store::empty(Phase::Opening)
            };
            store.cloud.home = home;
            store.begin(cx);
            if !store.is_on_cloud() {
                store.ask_prices(cx);
            }
            store
        })
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        match self.cloud.home.clone() {
            Home::Local => self.begin_local(cx),
            Home::Cloud(None) => {
                self.cloud.kept = Some(self.fresh_kept());
                self.account = AccountStanding::SignedOut { failed: None };
            }
            Home::Cloud(Some(workspace)) => self.open_cloud(workspace, cx),
        }
    }

    fn open_cloud(&mut self, workspace: CloudWorkspace, cx: &mut Context<Self>) {
        let kept = self.load_kept();
        self.account = match kept.account() {
            Some(account) => AccountStanding::SignedIn {
                email: account.email,
                name: account.name,
            },
            None => AccountStanding::SignedOut { failed: None },
        };
        self.cloud.workspace = Some(workspace);
        self.cloud.kept = Some(kept);
        self.sync_cloud_files();
        self.phase = Phase::Opening;
        self.start_line(cx);
    }

    /// The account kept in this workspace's folder, or an empty one on that file.
    pub(crate) fn load_kept(&self) -> KeptAccount {
        match &self.folder {
            Some(folder) => KeptAccount::load(folder.join(KEPT_FILE))
                .unwrap_or_else(|| KeptAccount::at(folder.join(KEPT_FILE))),
            None => KeptAccount::in_memory(),
        }
    }

    /// An empty account whose file is this workspace's `sign_in.json`, ready to be kept.
    fn fresh_kept(&self) -> KeptAccount {
        match &self.folder {
            Some(folder) => KeptAccount::at(folder.join(KEPT_FILE)),
            None => KeptAccount::in_memory(),
        }
    }

    /// The sign-in service the app uses: the one it was given, or Blank's own.
    pub fn sign_in_service(&self) -> SignInService {
        self.server_setup
            .sign_in
            .clone()
            .unwrap_or_else(blank_client::blank_sign_in)
    }

    /// Tells the Cloud file copies where their machine is, or that Cloud is not in use.
    fn sync_cloud_files(&self) {
        let Some(folder) = &self.folder else {
            return;
        };
        if let (Some(workspace), Some(kept)) = (&self.cloud.workspace, self.cloud.kept.clone()) {
            let config = self.sign_in_service();
            let passes = blank_client::CloudPasses::new(
                workspace.id.clone(),
                kept,
                Service::new(config.issuer, config.client),
                self.cloud.service.clone(),
            );
            let machine = blank_client::web::Machine::new(passes);
            crate::cloud_file::configure(folder, &workspace.id, machine);
        } else {
            crate::cloud_file::clear();
        }
    }

    /// Puts unsent Cloud changes in Downloads and removes the copies. Answers how many
    /// changes went into Downloads.
    fn leave_cloud_files(&mut self) -> usize {
        self.folder
            .as_ref()
            .map(|folder| crate::cloud_file::leave_all(&crate::cloud_file::root(folder)))
            .unwrap_or(0)
    }

    fn start_line(&mut self, cx: &mut Context<Self>) {
        let (Some(workspace), Some(kept)) = (self.cloud.workspace.clone(), self.cloud.kept.clone())
        else {
            return;
        };
        let config = self.sign_in_service();
        let service = Service::new(config.issuer, config.client);
        let passes = CloudPasses::new(
            workspace.id.clone(),
            kept,
            service,
            self.cloud.service.clone(),
        );
        let (notes, note_rx) = mpsc::channel();
        let passes = NoticedPasses::new(passes, notes);
        self.cloud.line_epoch += 1;
        let epoch = self.cloud.line_epoch;
        self.cloud.line_ever_open = false;
        self.cloud.line_starting = false;
        self.cloud.line_down_since = None;
        self.cloud.line_trying_since = Some(Instant::now());
        match Line::start(passes, Waits::default()) {
            Ok((line, mut updates)) => {
                self.cloud.line = Some(line);
                self.cloud.line_updates = Some(cx.spawn(async move |this, cx| {
                    while let Some(update) = updates.recv().await {
                        if this
                            .update(cx, |store, cx| store.line_update(epoch, update, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
                self.cloud.line_notes = Some(cx.spawn(async move |this, cx| {
                    loop {
                        while let Ok(note) = note_rx.try_recv() {
                            if this
                                .update(cx, |store, cx| store.line_note(epoch, note, cx))
                                .is_err()
                            {
                                return;
                            }
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(25))
                            .await;
                    }
                }));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(8)).await;
                    this.update(cx, |store, cx| {
                        if store.cloud.line_epoch == epoch && !store.cloud.line_ever_open {
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            Err(error) => {
                tracing::error!(reason = %format!("{error:#}"), "the line to the machine could not start");
                self.cloud.line_trying_since = None;
            }
        }
    }

    /// Takes what the passes the line asks for tell the store.
    fn line_note(&mut self, epoch: u64, note: PassNote, cx: &mut Context<Self>) {
        if epoch != self.cloud.line_epoch {
            return;
        }
        let starting = matches!(note, PassNote::Starting);
        if self.cloud.line_starting != starting {
            self.cloud.line_starting = starting;
            cx.notify();
        }
    }

    fn line_update(&mut self, epoch: u64, update: Update, cx: &mut Context<Self>) {
        if epoch != self.cloud.line_epoch {
            return;
        }
        match update {
            Update::Trying { .. } => {
                if !self.cloud.line_ever_open && self.cloud.line_trying_since.is_none() {
                    self.cloud.line_trying_since = Some(Instant::now());
                }
                if self.cloud.line_ever_open && self.cloud.line_down_since.is_none() {
                    self.cloud.line_down_since = Some(Instant::now());
                }
                cx.notify();
            }
            Update::Open {
                connection,
                notices,
            } => {
                self.cloud.line_ever_open = true;
                self.cloud.line_trying_since = None;
                self.cloud.line_starting = false;
                self.cloud.line_down_since = None;
                self.link = Some(connection.clone());
                self.hear(connection, notices, false, cx);
                self.cloud_line_opened(cx);
                crate::cloud_file::retry_now();
                cx.notify();
            }
            Update::Lost => {
                self.line_lost(cx);
                for seconds in [3, 30] {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_secs(seconds))
                            .await;
                        this.update(cx, |store, cx| {
                            if store.cloud.line_epoch == epoch
                                && store.cloud.line_down_since.is_some()
                            {
                                cx.notify();
                            }
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            Update::Over(reason) => self.line_over(reason, cx),
        }
    }

    /// Takes the line breaking off. What the windows show stays, and a request that already
    /// became a turn goes on being followed.
    fn line_lost(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        self.reading = None;
        self.looking = None;
        self.picking_ai = None;
        self.setting_up = None;
        self.stopping_set_up = None;
        self.approving_all = None;
        self.signing_out = None;
        let following = std::mem::take(&mut self.following);
        for follow in following {
            if follow.turn.is_none() {
                cx.emit(StoreEvent::Lost {
                    request: follow.request,
                });
            } else {
                self.following.push(follow);
            }
        }
        if self.cloud.line_ever_open && self.cloud.line_down_since.is_none() {
            self.cloud.line_down_since = Some(Instant::now());
        }
        cx.notify();
    }

    /// Takes the line ending for a reason that waiting does not heal.
    fn line_over(&mut self, reason: Reason, cx: &mut Context<Self>) {
        let saved = if matches!(reason, Reason::OtherVersion) {
            0
        } else {
            self.leave_cloud_files()
        };
        let line = self.cloud.line.take();
        self.cloud.line_updates = None;
        self.cloud.line_notes = None;
        self.cloud.line_epoch += 1;
        self.generation += 1;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        self.cloud.line_starting = false;
        self.cloud.line_trying_since = None;
        self.cloud.line_down_since = None;
        if let Some(line) = line {
            cx.background_spawn(async move {
                drop(line);
            })
            .detach();
        }
        match reason {
            Reason::SignInAgain => {
                if let Some(folder) = &self.folder
                    && let Err(error) = cloud::remember(folder, None)
                {
                    tracing::warn!(reason = %error, "cloud.json could not be written");
                }
                self.cloud.home = Home::Cloud(None);
                self.cloud.workspace = None;
                self.cloud.kept = Some(self.fresh_kept());
                self.account = AccountStanding::SignedOut { failed: None };
                self.sign_in_problem = None;
                self.sign_in_muted = false;
                self.phase = Phase::Opening;
                self.cloud.ended = None;
                self.forget_workspace();
            }
            other => {
                let owner = self
                    .cloud
                    .workspace
                    .as_ref()
                    .is_some_and(|workspace| workspace.role == Role::Admin);
                self.cloud.ended = Some(match other {
                    Reason::Closed if owner => EndedReason::ClosedOwner,
                    Reason::Closed => EndedReason::ClosedTeammate,
                    Reason::OtherVersion => EndedReason::OtherVersion,
                    _ => EndedReason::NoSeat,
                });
            }
        }
        if saved > 0 {
            cx.emit(StoreEvent::FilesInDownloads { count: saved });
        }
        cx.notify();
    }

    /// Starts the app's own server on this computer and connects to it.
    fn begin_local(&mut self, cx: &mut Context<Self>) {
        // The server is handed over through `starting`, so that quitting can wait for one
        // that is still on its way and stop it.
        let (started, starting) = mpsc::channel();
        self.starting = Some(starting);
        let setup = self.server_setup.clone();
        let start = cx.background_spawn(async move {
            // With nobody left to take it, the server is dropped here and stops itself.
            started.send(start_server(setup)).ok();
        });
        cx.spawn(async move |this, cx| {
            start.await;
            this.update(cx, |store: &mut Store, cx| store.started(cx))
                .ok();
        })
        .detach();
    }

    /// Goes to `workspace` on Cloud: stops the app's own server off the window's thread,
    /// keeps the account in `sign_in.json` here from now on, writes `cloud.json` and opens
    /// the line to its machine.
    pub fn go_to_cloud(&mut self, workspace: Workspace, cx: &mut Context<Self>) {
        if self.cloud.switching || self.is_on_cloud() {
            return;
        }
        self.clear_paid();
        self.cloud.switching = true;
        let place = CloudWorkspace {
            id: workspace.id,
            role: workspace.role,
        };
        self.cloud.home = Home::Cloud(Some(place.clone()));
        self.cloud.workspace = Some(place);
        self.cloud.ended = None;
        let server = self.server.take();
        self.starting = None;
        self.generation += 1;
        self._watching = None;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        let stopped = cx.background_spawn(async move {
            if let Some(mut server) = server
                && !server.stop()
            {
                tracing::error!("the Blank server did not stop by itself");
            }
        });
        cx.spawn(async move |this, cx| {
            stopped.await;
            this.update(cx, |store, cx| store.entered_cloud(cx)).ok();
        })
        .detach();
    }

    /// Takes the app's own server stopped, then keeps the account itself and opens the line.
    fn entered_cloud(&mut self, cx: &mut Context<Self>) {
        self.cloud.switching = false;
        let kept = self.load_kept();
        let workspace = self.cloud.workspace.clone();
        if let (Some(folder), Some(workspace)) = (&self.folder, &workspace)
            && let Err(error) = cloud::remember(folder, Some(workspace))
        {
            tracing::warn!(reason = %error, "cloud.json could not be written");
        }
        self.account = match kept.account() {
            Some(account) => AccountStanding::SignedIn {
                email: account.email,
                name: account.name,
            },
            None => AccountStanding::SignedOut { failed: None },
        };
        self.cloud.kept = Some(kept);
        self.sync_cloud_files();
        self.forget_workspace();
        self.fresh = false;
        self.cloud.prices = None;
        self.cloud.ended = None;
        self.phase = Phase::Opening;
        self.start_line(cx);
        cx.notify();
    }

    /// Goes back to this computer's own workspace: lets go of the line and removes
    /// `cloud.json` off the window's thread, then starts the app's own server.
    pub fn use_on_this_computer(&mut self, cx: &mut Context<Self>) {
        if self.cloud.switching {
            return;
        }
        let saved = self.leave_cloud_files();
        self.cloud.switching = true;
        let line = self.cloud.line.take();
        self.cloud.line_updates = None;
        self.cloud.line_notes = None;
        self.cloud.line_epoch += 1;
        self.generation += 1;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        self.cloud.home = Home::Local;
        self.cloud.workspace = None;
        self.cloud.kept = None;
        self.clear_paid();
        self.cloud.ended = None;
        self.cloud.line_down_since = None;
        self.cloud.line_trying_since = None;
        self.cloud.line_starting = false;
        self.cloud.prices = None;
        self.forget_workspace();
        self.fresh = workspace_is_new(self.server_setup.state_dir.as_ref());
        self.account = AccountStanding::NotAsked;
        self.sign_in_problem = None;
        self.sign_in_muted = false;
        self.phase = Phase::Opening;
        if saved > 0 {
            cx.emit(StoreEvent::FilesInDownloads { count: saved });
        }
        cx.notify();
        self.ask_prices(cx);
        let folder = self.folder.clone();
        let setup = self.server_setup.clone();
        let returned = cx.background_spawn(async move {
            drop(line);
            if let Some(folder) = folder
                && let Err(error) = cloud::forget(&folder)
            {
                tracing::warn!(reason = %error, "cloud.json could not be removed");
            }
            start_server(setup)
        });
        cx.spawn(async move |this, cx| {
            let result = returned.await;
            this.update(cx, |store, cx| {
                store.cloud.switching = false;
                store.started_result(result, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Whether a copy is being opened in place of the workspace on this computer.
    pub(crate) fn opens_copy(&self) -> bool {
        self.opening_copy
    }

    /// Opens `path` in place of the workspace at the next start of the app's own server.
    pub fn open_copy(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.opening_copy || self.cloud.switching {
            return;
        }
        let id = new_request();
        self.server_setup.open_copy = Some(path);
        self.server_setup.open_copy_id = Some(id);
        self.opening_copy = true;
        self.cloud.switching = true;
        self.stop_all(cx);
        let server = self.server.take();
        let line = self.cloud.line.take();
        self.cloud.line_updates = None;
        self.cloud.line_notes = None;
        self.cloud.line_epoch += 1;
        self.starting = None;
        self.generation += 1;
        self._watching = None;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        self.phase = Phase::Opening;
        self.fresh = false;
        self.forget_workspace();
        let setup = self.server_setup.clone();
        let started = cx.background_spawn(async move {
            if let Some(mut server) = server
                && !server.stop()
            {
                tracing::error!("the Blank server did not stop by itself");
            }
            drop(line);
            start_server(setup)
        });
        cx.spawn(async move |this, cx| {
            let result = started.await;
            this.update(cx, |store, cx| {
                store.cloud.switching = false;
                store.started_result(result, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes the end of opening a copy: on success this computer is where the business is
    /// and `cloud.json` goes, and every window is told how it ended.
    fn copy_finished(&mut self, result: Result<(), CopyProblem>, cx: &mut Context<Self>) {
        if !self.opening_copy {
            return;
        }
        self.opening_copy = false;
        self.server_setup.open_copy = None;
        self.server_setup.open_copy_id = None;
        if let Some(server) = self.server.as_mut() {
            server.forget_open_copy();
        }
        self.cloud.switching = false;
        if result.is_ok() {
            self.cloud.ended = None;
            self.cloud.home = Home::Local;
            self.cloud.workspace = None;
            self.cloud.kept = None;
            self.fresh = false;
            Drafts::forget_here(cx);
            if let Some(folder) = &self.folder
                && let Err(error) = cloud::forget(folder)
            {
                tracing::warn!(reason = %error, "cloud.json could not be removed");
            }
            self.ask_prices(cx);
        }
        cx.emit(StoreEvent::CopyOpened { result });
        cx.notify();
    }

    /// Forgets what the windows showed of the business they left.
    fn forget_workspace(&mut self) {
        self.reset_cloud_state();
        self.reading = None;
        self.looking = None;
        self.picking_ai = None;
        self.setting_up = None;
        self.stopping_set_up = None;
        self.approving_all = None;
        self.setup = AiSetup::default();
        self.asked_set_up = false;
        self.set_up_stepped = false;
        self.end_followed_page();
        self.ai_allowed = true;
        self.admin = true;
        self.mail_state.clear();
        self.whatsapp_state.clear();
        self.today_reading = Default::default();
        self.lists.clear();
        self.pages.clear();
        self.today.clear();
        self.day = None;
        self.date = None;
        self.time_zone = None;
        self.scheduled = 0;
        self.ai = None;
        self.ais.clear();
        self.chosen = None;
        self.picked = false;
        self.turns.clear();
        self.following.clear();
        self.changing_setup = None;
        self.conversation = None;
        self.writes = 0;
        self.ready = false;
        self.link = None;
        self.world += 1;
    }

    /// Counts changes of the business the windows show.
    pub fn world(&self) -> u64 {
        self.world
    }

    /// Whose things this computer keeps: one person in one workspace. What is kept for them is
    /// shown to nobody else, and not to them in another workspace.
    pub fn whose(&self) -> String {
        let account = self.cloud.kept.as_ref().and_then(KeptAccount::account);
        let email = match &self.account {
            AccountStanding::SignedIn { email, .. } => email.clone(),
            _ => None,
        };
        let person = account.map(|account| account.id).or(email);
        match &self.cloud.workspace {
            Some(workspace) => format!("{} {}", workspace.id, person.unwrap_or_default()),
            None => format!("{HERE} {}", person.unwrap_or_default()),
        }
    }

    /// Asks Blank's Cloud service for the prices of Cloud, in silence. Does nothing while a
    /// request is under way, while the business is on Cloud or in a preview store.
    pub fn ask_prices(&mut self, cx: &mut Context<Self>) {
        if self.preview || self.cloud.asking_prices || self.is_on_cloud() {
            return;
        }
        self.cloud.asking_prices = true;
        let cloud = self.cloud.service.clone();
        let asked = cx.background_spawn(async move {
            blank_client::block_on(async move { cloud.prices().await })
        });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| store.prices_answered(result, cx))
                .ok();
        })
        .detach();
    }

    /// Takes the Cloud service's answer about prices. An error changes nothing.
    fn prices_answered(
        &mut self,
        result: Result<blank_client::Prices, blank_client::CloudError>,
        cx: &mut Context<Self>,
    ) {
        self.cloud.asking_prices = false;
        let Ok(prices) = result else {
            return;
        };
        if self.is_on_cloud() {
            return;
        }
        let to_u32 = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
        self.cloud.prices = Some(crate::plan::Prices {
            open: prices.open,
            base: to_u32(prices.base),
            seat: to_u32(prices.seat),
            included: to_u32(prices.included),
        });
        cx.notify();
    }

    /// Asks the Cloud service what `me` says for the account the app's own server keeps,
    /// in silence. Does nothing while a request is under way or while the business is on
    /// Cloud.
    pub fn ask_me(&mut self, cx: &mut Context<Self>) {
        if self.preview
            || self.cloud.asking_me
            || self.is_on_cloud()
            || !matches!(self.account, AccountStanding::SignedIn { .. })
        {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.cloud.asking_me = true;
        let cloud = self.cloud.service.clone();
        let asked = cx.background_spawn(async move {
            let token = link.call::<call::AccountToken>(Nothing {}).await.ok()?;
            blank_client::block_on(async move { cloud.me(&token.access).await.ok() })
        });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store, cx| store.me_answered(result, cx))
                .ok();
        })
        .detach();
    }

    /// Takes the Cloud service's answer about this account's workspace, when one came.
    fn me_answered(&mut self, result: Option<Me>, cx: &mut Context<Self>) {
        self.cloud.asking_me = false;
        let Some(me) = result else {
            self.schedule_payment_poll(cx);
            return;
        };
        if self.is_on_cloud() {
            return;
        }
        self.cloud.me_answer = Some(me);
        self.cloud.me_at = Some(Instant::now());
        self.note_me(cx);
        self.consider_me(cx);
        self.schedule_payment_poll(cx);
        cx.notify();
    }

    /// Goes where the Cloud service says this account belongs, when it belongs on Cloud.
    fn consider_me(&mut self, cx: &mut Context<Self>) {
        if self.is_on_cloud() || self.cloud.switching || self.has_move_run() {
            return;
        }
        let Some(me) = self.cloud.me_answer.clone() else {
            return;
        };
        let Some(workspace) = me.workspace else {
            return;
        };
        if workspace.state == WorkspaceState::Closed {
            return;
        }
        match workspace.role {
            Role::Member => self.go_to_cloud(workspace, cx),
            Role::Admin => {
                if matches!(self.phase, Phase::Open) && !self.has_local_business() {
                    self.go_to_cloud(workspace, cx);
                }
            }
        }
    }

    /// The prices for Cloud, when they are known.
    pub fn prices(&self) -> Option<crate::plan::Prices> {
        self.cloud.prices
    }

    /// What the Cloud service last said about this account's workspace.
    pub fn cloud_me(&self) -> Option<&Me> {
        self.cloud.me_answer.as_ref()
    }

    /// Why the business on Cloud ended for good, when it did.
    pub fn ended(&self) -> Option<EndedReason> {
        self.cloud.ended
    }

    /// The workspace on Cloud this computer opens, when it opens one.
    pub fn cloud_workspace(&self) -> Option<&CloudWorkspace> {
        self.cloud.workspace.as_ref()
    }

    /// The account this computer keeps while its business is on Cloud.
    pub fn kept_account(&self) -> Option<KeptAccount> {
        self.cloud.kept.clone()
    }

    /// The client for Blank's Cloud service.
    pub fn cloud_service(&self) -> blank_client::Cloud {
        self.cloud.service.clone()
    }

    /// What the top bar says while the line to a Cloud machine is down.
    pub fn cloud_notice(&self) -> Option<CloudNotice> {
        if !self.cloud.line_ever_open {
            return None;
        }
        let elapsed = self.cloud.line_down_since?.elapsed();
        if elapsed >= Duration::from_secs(30) {
            Some(CloudNotice::NoConnection)
        } else if elapsed >= Duration::from_secs(3) {
            Some(CloudNotice::Reconnecting)
        } else {
            None
        }
    }

    /// What a window shows while its Cloud workspace was never open yet.
    pub fn cloud_opening(&self) -> Option<CloudOpening> {
        if self.cloud.line_ever_open || self.cloud.workspace.is_none() {
            return None;
        }
        if self.cloud.line_starting {
            Some(CloudOpening::Starting)
        } else if self
            .cloud
            .line_trying_since
            .is_some_and(|since| since.elapsed() >= Duration::from_secs(8))
        {
            Some(CloudOpening::Unreachable)
        } else {
            None
        }
    }

    /// Makes a waiting line to a machine try again at once.
    pub fn try_line_now(&self) {
        if let Some(line) = &self.cloud.line {
            line.try_now();
        }
    }

    /// Takes a window coming to the front: a waiting line tries at once, and `me` is asked
    /// again when the last answer is ten minutes old.
    pub fn came_to_front(&mut self, cx: &mut Context<Self>) {
        self.try_line_now();
        if !self.is_on_cloud() && matches!(self.account, AccountStanding::SignedIn { .. }) {
            let stale = self
                .cloud
                .me_at
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(10 * 60));
            if stale {
                self.ask_me(cx);
            }
        }
    }

    /// The folder the workspace and `cloud.json` live in, when one is known.
    pub fn workspace_folder(&self) -> Option<&std::path::Path> {
        self.folder.as_deref()
    }

    /// Whether the workspace holds anything yet. `None` while the workspace is not open.
    pub fn holds(&self, cx: &App) -> Option<Task<anyhow::Result<bool>>> {
        let link = self.open_link()?.clone();
        Some(cx.background_spawn(async move {
            link.call::<call::Holds>(Nothing {})
                .await
                .map(|state| state.holds)
        }))
    }

    /// Whether this computer opens its business on Cloud.
    pub fn is_on_cloud(&self) -> bool {
        matches!(self.cloud.home, crate::cloud::Home::Cloud(_)) || self.cloud.workspace.is_some()
    }

    /// A store for a workspace that could not be opened.
    pub fn failed(reason: impl Into<String>) -> Store {
        Store::empty(Phase::Failed(reason.into()))
    }

    /// A store for a picture of the window while the server starts again.
    pub fn restarting() -> Store {
        Store::empty(Phase::Restarting)
    }

    /// A store that holds nothing yet.
    fn empty(phase: Phase) -> Store {
        Store {
            server: None,
            link: None,
            starting: None,
            ready: false,
            fresh: false,
            phase,
            lists: Vec::new(),
            may_arrange: false,
            scheduled: 0,
            pages: Vec::new(),
            today: Vec::new(),
            day: None,
            date: None,
            time_zone: None,
            ai: None,
            ais: Vec::new(),
            chosen: None,
            picked: false,
            setup: AiSetup::default(),
            asked_set_up: false,
            set_up_stepped: false,
            followed_page: None,
            page_catcher: None,
            page_task: None,
            code_needed: false,
            code_sending: false,
            code_sent: false,
            page_blocked: false,
            ai_allowed: true,
            admin: true,
            mail_state: crate::store_mail::MailState::default(),
            whatsapp_state: crate::store_whatsapp::WhatsAppState::default(),
            today_reading: Default::default(),
            account: AccountStanding::NotAsked,
            sign_in_attempt: None,
            sign_in_problem: None,
            sign_in_muted: false,
            signing_out: None,
            reading: None,
            looking: None,
            picking_ai: None,
            setting_up: None,
            stopping_set_up: None,
            writes: 0,
            approving_all: None,
            turns: Vec::new(),
            following: Vec::new(),
            changing_setup: None,
            preview: false,
            conversation: None,
            restarts: Restarts::new(),
            generation: 0,
            folder: None,
            server_setup: Setup::default(),
            cloud: CloudState::new(),
            cloud_settings: crate::settings_cloud::CloudStore::default(),
            moving_up: crate::moving_up::MovingUp::new(),
            opening_copy: false,
            world: 0,
            _watching: None,
            _hearing: None,
        }
    }

    fn started(&mut self, cx: &mut Context<Self>) {
        // Quitting may have taken the server already.
        let Some(result) = self
            .starting
            .take()
            .and_then(|starting| starting.try_recv().ok())
        else {
            return;
        };
        self.started_result(result, cx);
    }

    /// Takes the app's own server once it is started, or why it did not start.
    fn started_result(&mut self, result: anyhow::Result<Started>, cx: &mut Context<Self>) {
        match result {
            Ok(Started {
                server,
                link,
                notices,
            }) => {
                let ended = server.ended();
                self.server = Some(server);
                self.link = Some(link.clone());
                let generation = self.hear(link, notices, true, cx);
                self._watching = Some(cx.spawn(async move |this, cx| {
                    ended.wait().await;
                    this.update(cx, |store: &mut Store, cx| store.lost(generation, cx))
                        .ok();
                }));
            }
            Err(error) => {
                let reason = format!("{error:#}");
                tracing::error!(%reason, "the Blank server could not be started");
                if self.opening_copy {
                    self.copy_finished(Err(CopyProblem::Damaged), cx);
                }
                self.phase = Phase::Failed(reason);
                cx.notify();
            }
        }
    }

    /// Starts listening to `link` and its notices, and answers the generation of that
    /// connection. When `watch_end` is true, the end of the notices is taken as the server
    /// going away.
    fn hear(
        &mut self,
        link: Connection,
        mut notices: Notices,
        watch_end: bool,
        cx: &mut Context<Self>,
    ) -> u64 {
        self.generation += 1;
        let generation = self.generation;
        self._hearing = Some(cx.spawn(async move |this, cx| {
            // Where the server stands now. What changes later, it says unasked.
            if let Ok(status) = link.call::<call::Status>(Nothing {}).await
                && this
                    .update(cx, |store, cx| store.heard_status(generation, status, cx))
                    .is_err()
            {
                return;
            }
            while let Some(notice) = notices.recv().await {
                if this
                    .update(cx, |store, cx| store.heard_if(generation, notice, cx))
                    .is_err()
                {
                    return;
                }
            }
            if watch_end {
                // The connection closed, and the store did not close it.
                this.update(cx, |store, cx| store.lost(generation, cx)).ok();
            }
        }));
        generation
    }

    /// Takes a status from the connection `generation`, unless it is an older one.
    fn heard_status(&mut self, generation: u64, status: Status, cx: &mut Context<Self>) {
        if generation == self.generation {
            self.status(status, cx);
        }
    }

    /// Takes a notice from the connection `generation`, unless it is an older one.
    fn heard_if(&mut self, generation: u64, notice: Notice, cx: &mut Context<Self>) {
        if generation == self.generation {
            self.heard(notice, cx);
        }
    }

    /// Takes where the server stands. The workspace is read once when it opens, and after
    /// that only when the server says that something changed.
    fn status(&mut self, status: Status, cx: &mut Context<Self>) {
        let previous_setup = self.setup.clone();
        let Status {
            workspace,
            turns,
            ai,
            ais,
            chosen,
            picked,
            setup,
            ai_allowed,
            admin,
            account,
            copy_problem,
        } = status;
        if self.turns != turns {
            self.turns = turns;
            cx.notify();
        }
        if self.ai != ai {
            self.ai = ai;
            cx.notify();
        }
        if self.ais != ais {
            self.ais = ais;
            cx.notify();
        }
        if self.chosen != chosen {
            self.chosen = chosen;
            cx.notify();
        }
        if self.picked != picked {
            self.picked = picked;
            cx.notify();
        }
        if self.setup != setup {
            self.setup = setup;
            cx.notify();
        }
        self.setup_page_changed(&previous_setup, cx);
        if self.ai_allowed != ai_allowed {
            self.ai_allowed = ai_allowed;
            cx.notify();
        }
        if self.admin != admin {
            self.admin = admin;
            cx.notify();
        }
        if !self.is_on_cloud() {
            let account = *account;
            if self.account != account {
                self.account = account;
                cx.notify();
            }
        }
        let finishing_copy = if self.opening_copy {
            match &workspace {
                WorkspacePhase::Open => Some(match &copy_problem {
                    Some(code) => Err(CopyProblem::from_code(code)),
                    None => Ok(()),
                }),
                WorkspacePhase::Failed { .. } => Some(Err(CopyProblem::Damaged)),
                WorkspacePhase::Opening => None,
            }
        } else {
            None
        };
        if let Some(result) = finishing_copy {
            self.copy_finished(result, cx);
        }
        let signed_out = matches!(self.account, AccountStanding::SignedOut { .. });
        if signed_out {
            self.cloud.me_answer = None;
            self.cloud.me_at = None;
            self.clear_paid();
        } else if !self.is_on_cloud()
            && matches!(self.account, AccountStanding::SignedIn { .. })
            && self.cloud.me_at.is_none()
        {
            self.ask_me(cx);
        }
        match workspace {
            WorkspacePhase::Opening => {}
            WorkspacePhase::Open => {
                if !self.ready && !signed_out {
                    tracing::info!("the workspace is open");
                    self.ready = true;
                    self.read(cx);
                    // What changed while there was no connection was told to nobody.
                    cx.emit(StoreEvent::Changed);
                    self.whatsapp_opened(cx);
                    self.cloud_items_ready(cx);
                }
            }
            WorkspacePhase::Failed { reason } => {
                tracing::error!(%reason, "the workspace could not be opened");
                self.ready = false;
                self.phase = Phase::Failed(reason);
                cx.notify();
            }
        }
        self.tell_follows(cx);
    }

    /// Takes what the server says unasked.
    fn heard(&mut self, notice: Notice, cx: &mut Context<Self>) {
        match notice {
            Notice::Status(status) => self.status(*status, cx),
            // While a decision of this store's own is carried out, `read` waits for it.
            Notice::Changed => {
                crate::cloud_file::note_changed();
                cx.emit(StoreEvent::Changed);
                self.read(cx)
            }
            Notice::Scheduled => self.scheduled_changed(cx),
            Notice::Picture(asked) => self.draw_picture(*asked, cx),
            Notice::Mail(mailbox) => self.mail_changed(*mailbox, cx),
            Notice::WhatsApp(news) => self.whatsapp_changed(news, cx),
        }
    }

    /// Draws the picture the server asked for, with the window's own size when the
    /// request names none, and hands the server what was drawn or why nothing was.
    fn draw_picture(&mut self, asked: PictureAsked, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        let mode = cx.theme().mode;
        let own_size = cx
            .windows()
            .into_iter()
            .next()
            .and_then(|window| window.update(cx, |_, window, _| window.bounds()).ok())
            .map(|bounds| LookSize {
                width: f32::from(bounds.size.width).round().max(1.0) as u32,
                height: f32::from(bounds.size.height).round().max(1.0) as u32,
            });
        let id = asked.id;
        let answer = match asked.size.or(own_size) {
            Some(size) => match crate::look::draw(asked.screen, asked.content, size, mode) {
                Ok(png) => PictureAnswer {
                    id,
                    png: Some(png_base64(&png)),
                    reason: None,
                    size: Some(size),
                },
                Err(reason) => PictureAnswer {
                    id,
                    png: None,
                    reason: Some(reason),
                    size: None,
                },
            },
            None => PictureAnswer {
                id,
                png: None,
                reason: Some("No window of Blank is open, so there is no picture.".to_string()),
                size: None,
            },
        };
        cx.spawn(async move |_this, _cx| {
            if let Err(error) = link.call::<call::Picture>(answer).await {
                tracing::warn!(reason = %format!("{error:#}"), "a picture's answer could not reach the server");
            }
        })
        .detach();
    }

    /// The server went away while the app was running, unless it was an earlier server than
    /// the one the store follows now.
    fn lost(&mut self, generation: u64, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        tracing::error!("the connection to the Blank server closed");
        self.generation += 1;
        self.link = None;
        self.ready = false;
        self.reading = None;
        self.looking = None;
        self.picking_ai = None;
        self.setting_up = None;
        self.stopping_set_up = None;
        self.approving_all = None;
        self.setup = AiSetup::default();
        self.asked_set_up = false;
        self.set_up_stepped = false;
        self.end_followed_page();
        self.ai_allowed = true;
        self.admin = true;
        self.mail_state.clear();
        self.whatsapp_state.clear();
        self.today_reading = Default::default();
        let was_signing_in = self.sign_in_attempt.is_some();
        self.give_up_sign_in();
        if was_signing_in {
            self.sign_in_problem = None;
            self.sign_in_muted = true;
        }
        self.signing_out = None;
        self.conversation = None;
        let following = std::mem::take(&mut self.following);
        self.changing_setup = None;
        for follow in following {
            cx.emit(StoreEvent::Lost {
                request: follow.request,
            });
        }
        if self.preview || !self.restarts.allow(Instant::now()) {
            self.server = None;
            self.phase = Phase::Failed(SERVER_GONE.to_string());
            if self.opening_copy {
                self.copy_finished(Err(CopyProblem::Damaged), cx);
            }
            cx.notify();
            return;
        }
        tracing::info!("starting the Blank server again");
        self.phase = Phase::Restarting;
        self.start_again(cx);
        cx.notify();
    }

    /// Starts the app's own server again with the same setup, and returns at once.
    fn start_again(&mut self, cx: &mut Context<Self>) {
        let Some(mut server) = self.server.take() else {
            self.phase = Phase::Failed(SERVER_GONE.to_string());
            return;
        };
        let (started, starting) = mpsc::channel();
        self.starting = Some(starting);
        let start = cx.background_spawn(async move {
            let result = match server.restart() {
                Ok((link, notices)) => Ok(Started {
                    server,
                    link,
                    notices,
                }),
                Err(error) => Err(error),
            };
            // With nobody left to take it, a server that started again is dropped here and
            // stops itself.
            started.send(result).ok();
        });
        cx.spawn(async move |this, cx| {
            start.await;
            this.update(cx, |store: &mut Store, cx| store.started(cx))
                .ok();
        })
        .detach();
    }

    /// The connection, while the server has the workspace open.
    pub(crate) fn open_link(&self) -> Option<&Connection> {
        self.link.as_ref().filter(|_| self.ready)
    }

    /// The open line to a Cloud machine, when there is one.
    pub(crate) fn cloud_line(&self) -> Option<Connection> {
        self.open_link().cloned()
    }

    /// Reads again what the windows show. Does nothing while the workspace is not open.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if self.writes > 0 || self.approving_all.is_some() {
            return;
        }
        let Some(link) = self.open_link().cloned() else {
            return;
        };
        self.read_mail(cx);
        self.read_whatsapp(cx);
        // All three are asked at once, and the server works on them side by side.
        let lists = link.call::<call::Lists>(Nothing {});
        let today = link.call::<call::Today>(Nothing {});
        let pages = link.call::<call::Pages>(Nothing {});
        self.reading = Some(cx.spawn(async move |this, cx| {
            let lists = lists.await;
            let today = today.await;
            let pages = pages.await;
            this.update(cx, |store: &mut Store, cx| {
                store.read_done(lists, today, pages, cx)
            })
            .ok();
        }));
    }

    fn read_done(
        &mut self,
        lists: anyhow::Result<Lists>,
        today: anyhow::Result<TodayRows>,
        pages: anyhow::Result<Pages>,
        cx: &mut Context<Self>,
    ) {
        self.reading = None;
        match (lists, today) {
            (Ok(lists), Ok(today)) => {
                self.may_arrange = lists.may_arrange;
                self.lists = lists.lists;
                self.take_today(today, cx);
                self.pages = match pages {
                    Ok(pages) => pages.pages,
                    Err(_) => {
                        tracing::warn!("the workspace's pages could not be read");
                        Vec::new()
                    }
                };
                self.phase = Phase::Open;
                if self.cloud.me_answer.is_some() {
                    self.consider_me(cx);
                }
            }
            (Err(error), _) | (_, Err(error)) => {
                let reason = format!("{error:#}");
                tracing::error!(%reason, "the workspace could not be read");
                self.phase = Phase::Failed(reason);
            }
        }
        self.read_today_if_stale(cx);
        cx.notify();
    }

    /// Takes the rows of Today as they were read last.
    pub(crate) fn take_today(&mut self, rows: TodayRows, cx: &mut Context<Self>) {
        let TodayRows {
            day,
            date,
            time_zone,
            items,
            scheduled,
        } = rows;
        if self.scheduled != scheduled {
            self.scheduled = scheduled;
            cx.notify();
        }
        let times = (&self.day, &self.date, &self.time_zone) != (&day, &date, &time_zone);
        if times || self.today != items {
            self.today = items;
            self.day = day;
            self.date = date;
            self.time_zone = time_zone;
            cx.notify();
        }
    }

    /// Asks the server to pick the AI named `adapter`. Does nothing while a pick is
    /// already under way or while there is no connection to the server.
    pub fn pick_ai(&mut self, adapter: &str, cx: &mut Context<Self>) {
        if self.picking_ai.is_some() {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.forget_setup_asking();
        let asked = link.call::<call::PickAi>(AiPick {
            adapter: adapter.to_string(),
        });
        let named = adapter.to_string();
        self.picking_ai = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store: &mut Store, cx| {
                store.picked_ai(named, result, cx)
            })
            .ok();
        }));
        cx.notify();
    }

    /// Asks the server to pick `adapter`, then asks it to set the picked AI up once the pick
    /// went through. Does nothing while a pick or a set-up is already under way or while
    /// there is no connection to the server.
    pub fn pick_ai_and_set_up(&mut self, adapter: &str, cx: &mut Context<Self>) {
        if self.picking_ai.is_some() || self.setting_up.is_some() {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.forget_setup_asking();
        let asked = link.call::<call::PickAi>(AiPick {
            adapter: adapter.to_string(),
        });
        let named = adapter.to_string();
        self.picking_ai = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            let picked = result.is_ok();
            this.update(cx, |store: &mut Store, cx| {
                store.picked_ai(named, result, cx);
                if picked {
                    store.set_up(cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Takes the server's answer to picking an AI.
    fn picked_ai(
        &mut self,
        adapter: String,
        result: anyhow::Result<Status>,
        cx: &mut Context<Self>,
    ) {
        self.picking_ai = None;
        match result {
            Ok(status) => self.status(status, cx),
            Err(error) => tracing::warn!(
                agent = %adapter,
                reason = %format!("{error:#}"),
                "an AI could not be picked"
            ),
        }
        cx.notify();
    }

    /// Whether the server was asked to pick an AI and has not answered yet.
    pub fn is_picking_ai(&self) -> bool {
        self.picking_ai.is_some()
    }

    /// Asks the server to look again at how the AI stands. Does nothing while a look is
    /// already under way or while there is no connection to the server.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.looking.is_some() {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        let asked = link.call::<call::Look>(Nothing {});
        self.looking = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store: &mut Store, cx| store.look_done(result, cx))
                .ok();
        }));
        cx.notify();
    }

    /// Takes the server's answer to a look at how the AI stands, and says that no look is
    /// under way any more.
    fn look_done(&mut self, result: anyhow::Result<Status>, cx: &mut Context<Self>) {
        self.looking = None;
        match result {
            Ok(status) => self.status(status, cx),
            Err(_) => tracing::warn!("a look at how the AI stands could not be carried out"),
        }
        cx.notify();
    }

    /// Asks the server to set the AI up. Does nothing while an ask to set it up is already
    /// under way or while there is no connection to the server.
    pub fn set_up(&mut self, cx: &mut Context<Self>) {
        if self.setting_up.is_some() {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.asked_set_up = true;
        self.set_up_stepped = false;
        self.end_followed_page();
        let asked = link.call::<call::SetUp>(Nothing {});
        self.setting_up = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store: &mut Store, cx| store.set_up_done(result, cx))
                .ok();
        }));
        cx.notify();
    }

    /// Takes the server's answer to an ask to set the AI up, and says that no ask is under
    /// way any more.
    fn set_up_done(&mut self, result: anyhow::Result<Status>, cx: &mut Context<Self>) {
        self.setting_up = None;
        match result {
            Ok(status) => self.status(status, cx),
            Err(_) => tracing::warn!("an ask to set the AI up could not be carried out"),
        }
        cx.notify();
    }

    /// Asks the server to stop setting the AI up. Does nothing while an ask to stop it is
    /// already under way or while there is no connection to the server.
    pub fn stop_set_up(&mut self, cx: &mut Context<Self>) {
        if self.stopping_set_up.is_some() {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.forget_setup_asking();
        let asked = link.call::<call::StopSetUp>(Nothing {});
        self.stopping_set_up = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store: &mut Store, cx| {
                store.stop_set_up_done(result, cx)
            })
            .ok();
        }));
        cx.notify();
    }

    /// Takes the server's answer to an ask to stop setting the AI up, and says that no ask
    /// to stop it is under way any more.
    fn stop_set_up_done(&mut self, result: anyhow::Result<Status>, cx: &mut Context<Self>) {
        self.stopping_set_up = None;
        match result {
            Ok(status) => self.status(status, cx),
            Err(_) => tracing::warn!("an ask to stop setting the AI up could not be carried out"),
        }
        cx.notify();
    }

    /// Whether the workspace folder held no database before this start of the app. Known from
    /// the moment the store is made and never changes. A store for a failed workspace is not
    /// fresh.
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// Which step of the first run a workspace is on, or `None` when it is past the first
    /// run or could not be opened.
    pub fn first_run(&self) -> Option<FirstRunStep> {
        if self.preview || !self.admin {
            return None;
        }
        let step = first_run_step(
            &self.phase,
            self.fresh,
            &self.lists,
            &self.today,
            &self.turns,
            self.ai.as_ref(),
        )?;
        // A request sent from the Ready screen keeps that screen until its turn is over.
        if self.changing_setup.is_some() && step == FirstRunStep::Build {
            return Some(FirstRunStep::Ready);
        }
        // With more than one AI offered, a ready AI does not move on by itself until a
        // person has picked one.
        if step == FirstRunStep::Describe && self.ais.len() > 1 && !self.picked {
            return Some(FirstRunStep::Connect);
        }
        Some(step)
    }

    /// Whether a change asked for from the Ready screen is still being made.
    pub fn is_changing_setup(&self) -> bool {
        self.changing_setup.is_some()
    }

    /// Asks the server what the throwaway setup preview workspace is made from. `None` while
    /// the workspace is not open or is itself a preview.
    pub fn setup_preview(&self, cx: &App) -> Option<Task<anyhow::Result<SetupPreview>>> {
        if self.preview {
            return None;
        }
        let link = self.open_link()?.clone();
        Some(cx.background_spawn(async move { link.call::<call::SetupPreview>(Nothing {}).await }))
    }

    /// The work asked of the AI, as the server last told it, oldest first.
    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    /// The workspace's lists, in the order the top bar shows them.
    pub fn lists(&self) -> &[ListSummary] {
        &self.lists
    }

    /// The workspace's pages, in the order the top bar shows them.
    pub fn page_summaries(&self) -> &[PageSummary] {
        &self.pages
    }

    /// Today's rows, as last read.
    pub fn today(&self) -> &[TodayItem] {
        &self.today
    }

    /// The day as Today's title says it: `Friday, December 18`. `None` until it has been read.
    pub fn day(&self) -> Option<&str> {
        self.day.as_deref()
    }

    /// The workspace's day as `YYYY-MM-DD`. `None` until it has been read.
    pub fn date(&self) -> Option<&str> {
        self.date.as_deref()
    }

    /// The name of the workspace's time zone. `None` while it is not known, where this
    /// computer's own is used.
    pub fn time_zone(&self) -> Option<&str> {
        self.time_zone.as_deref()
    }

    /// How the AI stands, as the server last said. `None` until the server has said.
    pub fn ai(&self) -> Option<&AiStanding> {
        self.ai.as_ref()
    }

    /// Every offered AI with how it stands, in the order offered.
    pub fn ais(&self) -> &[AiStanding] {
        &self.ais
    }

    /// The adapter name of the chosen AI, as the server last said.
    pub fn chosen_ai(&self) -> Option<&str> {
        self.chosen.as_deref()
    }

    /// How setting the AI up stands, as the server last said. The default until the server
    /// says.
    pub fn setup(&self) -> &AiSetup {
        &self.setup
    }

    /// Whether the person using Blank may ask the AI, as the server last said.
    pub fn ai_allowed(&self) -> bool {
        self.ai_allowed
    }

    /// How signing in to Blank stands, as the server last said.
    pub fn account(&self) -> &AccountStanding {
        &self.account
    }

    /// The screen the window shows for signing in, or `None` when this server asks for no
    /// sign-in or someone is signed in.
    pub fn sign_in_screen(&self) -> Option<SignInScreen> {
        match &self.account {
            AccountStanding::NotAsked | AccountStanding::SignedIn { .. } => None,
            AccountStanding::SignedOut { failed } => {
                if self.sign_in_attempt.is_some() {
                    Some(SignInScreen::Waiting)
                } else {
                    Some(SignInScreen::SignIn {
                        problem: if self.sign_in_muted {
                            None
                        } else {
                            self.sign_in_problem
                                .clone()
                                .or_else(|| failed.as_ref().map(SignInProblem::from_failure))
                        },
                    })
                }
            }
        }
    }

    /// Asks the server to begin signing in, opens the sign-in page in the person's browser,
    /// waits for the browser to come back and finishes signing in. Does nothing while an
    /// attempt is already under way or while there is no connection to the server.
    pub fn sign_in(&mut self, cx: &mut Context<Self>) {
        if self.sign_in_attempt.is_some() {
            return;
        }
        if self.is_on_cloud() {
            self.sign_in_cloud(cx);
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.sign_in_problem = None;
        self.sign_in_muted = false;
        tracing::info!("a sign-in attempt was asked for");
        let task = cx.spawn(async move |this, cx| {
            let result: Result<(), SignInProblem> = async {
                let catcher = cx
                    .background_spawn(async move { Catcher::start() })
                    .await
                    .map_err(|_| SignInProblem::DidNotFinish)?;
                let give_up = catcher.give_up();
                let redirect = catcher.address().to_string();
                this.update(cx, |store: &mut Store, cx| {
                    store.sign_in_got_catcher(give_up, cx)
                })
                .map_err(|_| SignInProblem::DidNotFinish)?;
                let url = link
                    .call::<call::SignInBegin>(SignInRedirect { redirect })
                    .await
                    .map(|answer| answer.url)
                    .map_err(|_| SignInProblem::DidNotFinish)?;
                let shown = url.clone();
                this.update(cx, |store: &mut Store, cx| store.sign_in_got_url(shown, cx))
                    .map_err(|_| SignInProblem::DidNotFinish)?;
                cx.background_spawn(async move { open_in_browser(&url) })
                    .await
                    .map_err(|_| SignInProblem::Browser)?;
                let (said, heard) = mpsc::channel();
                std::thread::Builder::new()
                    .name("blank-sign-in".to_string())
                    .spawn(move || {
                        said.send(catcher.wait()).ok();
                    })
                    .map_err(|_| SignInProblem::DidNotFinish)?;
                let callback = loop {
                    match heard.try_recv() {
                        Ok(callback) => break callback,
                        Err(mpsc::TryRecvError::Empty) => {
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                        }
                        Err(mpsc::TryRecvError::Disconnected) => {
                            return Err(SignInProblem::DidNotFinish);
                        }
                    }
                };
                let Some(callback) = callback else {
                    return Err(SignInProblem::DidNotFinish);
                };
                let result = link
                    .call::<call::SignInFinish>(SignInCode {
                        code: callback.code,
                        state: callback.state,
                    })
                    .await;
                this.update(cx, |store: &mut Store, cx| {
                    store.sign_in_finished(result, cx)
                })
                .map_err(|_| SignInProblem::DidNotFinish)?;
                Ok(())
            }
            .await;
            if let Err(problem) = result {
                this.update(cx, |store: &mut Store, cx| {
                    store.sign_in_failed(problem, cx)
                })
                .ok();
            }
        });
        self.sign_in_attempt = Some(SignInAttempt {
            give_up: None,
            url: None,
            task,
        });
        cx.notify();
    }

    /// Takes a sign-in with Cloud finished: opens the workspace, shows that it is closed, or
    /// goes back to this computer's own workspace.
    pub fn cloud_signed_in(&mut self, account: Account, me: Me, cx: &mut Context<Self>) {
        self.sign_in_attempt = None;
        self.sign_in_problem = None;
        self.sign_in_muted = false;
        self.account = AccountStanding::SignedIn {
            email: account.email,
            name: account.name,
        };
        let Some(workspace) = me.workspace else {
            self.use_on_this_computer(cx);
            cx.notify();
            return;
        };
        if workspace.state == WorkspaceState::Closed && workspace.role != Role::Admin {
            self.use_on_this_computer(cx);
            cx.notify();
            return;
        }
        let place = CloudWorkspace {
            id: workspace.id,
            role: workspace.role,
        };
        if let Some(folder) = &self.folder
            && let Err(error) = cloud::remember(folder, Some(&place))
        {
            tracing::warn!(reason = %error, "cloud.json could not be written");
        }
        self.cloud.home = Home::Cloud(Some(place.clone()));
        self.cloud.workspace = Some(place);
        self.clear_paid();
        self.phase = Phase::Opening;
        if workspace.state == WorkspaceState::Closed {
            self.cloud.ended = Some(EndedReason::ClosedOwner);
        } else {
            self.cloud.ended = None;
            self.forget_workspace();
            self.start_line(cx);
        }
        cx.notify();
    }

    /// Signs in with the Cloud account without any server of this computer. The attempt
    /// keeps the account in `sign_in.json` and asks the Cloud service where it belongs.
    fn sign_in_cloud(&mut self, cx: &mut Context<Self>) {
        let kept = self.cloud.kept.clone().unwrap_or_else(|| self.fresh_kept());
        self.cloud.kept = Some(kept.clone());
        let config = self.sign_in_service();
        let cloud = self.cloud.service.clone();
        self.sign_in_problem = None;
        self.sign_in_muted = false;
        tracing::info!("a sign-in attempt was asked for");
        let task = cx.spawn(async move |this, cx| {
            let result: Result<(), SignInProblem> = async {
                let catcher = cx
                    .background_spawn(async move { Catcher::start() })
                    .await
                    .map_err(|_| SignInProblem::DidNotFinish)?;
                let give_up = catcher.give_up();
                let redirect = catcher.address().to_string();
                this.update(cx, |store: &mut Store, cx| {
                    store.sign_in_got_catcher(give_up, cx)
                })
                .map_err(|_| SignInProblem::DidNotFinish)?;
                let issuer = config.issuer.clone();
                let client = config.client.clone();
                let begin_redirect = redirect.clone();
                let started = cx
                    .background_spawn(async move {
                        blank_client::block_on(async move {
                            Service::new(issuer, client).begin(&begin_redirect).await
                        })
                    })
                    .await
                    .map_err(cloud_sign_in_broken)?;
                let url = started.url.clone();
                let verifier = started.verifier.clone();
                let state = started.state.clone();
                this.update(cx, |store: &mut Store, cx| {
                    store.sign_in_got_url(url.clone(), cx)
                })
                .map_err(|_| SignInProblem::DidNotFinish)?;
                cx.background_spawn(async move { open_in_browser(&url) })
                    .await
                    .map_err(|_| SignInProblem::Browser)?;
                let Some(callback) = cx
                    .background_spawn(async move {
                        blank_client::block_on(async move {
                            blank_client::wait_for_browser(catcher).await
                        })
                    })
                    .await
                else {
                    return Err(SignInProblem::DidNotFinish);
                };
                let traded = cx
                    .background_spawn(async move {
                        blank_client::block_on(async move {
                            if callback.state != state {
                                return Err(SignInProblem::DidNotFinish);
                            }
                            let service = Service::new(config.issuer, config.client);
                            let tokens = service
                                .trade_code(&callback.code, &redirect, &verifier)
                                .await
                                .map_err(cloud_sign_in_broken)?;
                            let account = service
                                .userinfo(&tokens.access)
                                .await
                                .map_err(cloud_sign_in_broken)?;
                            if kept.keep(tokens.refresh, account.clone()).is_err() {
                                return Err(SignInProblem::DidNotFinish);
                            }
                            let me = cloud
                                .me_kept(&kept, &service)
                                .await
                                .map_err(cloud_sign_in_error)?;
                            Ok::<_, SignInProblem>((account, me))
                        })
                    })
                    .await?;
                let (account, me) = traded;
                this.update(cx, |store: &mut Store, cx| {
                    store.cloud_signed_in(account, me, cx)
                })
                .map_err(|_| SignInProblem::DidNotFinish)?;
                Ok(())
            }
            .await;
            if let Err(problem) = result {
                this.update(cx, |store: &mut Store, cx| {
                    store.sign_in_failed(problem, cx)
                })
                .ok();
            }
        });
        self.sign_in_attempt = Some(SignInAttempt {
            give_up: None,
            url: None,
            task,
        });
        cx.notify();
    }

    /// Opens the sign-in page of the attempt under way in the person's browser again.
    pub fn open_browser_again(&mut self, cx: &mut Context<Self>) {
        let url = self
            .sign_in_attempt
            .as_ref()
            .and_then(|attempt| attempt.url.clone());
        let Some(url) = url else {
            return;
        };
        if open_in_browser(&url).is_err() {
            tracing::warn!("the sign-in page could not be opened in the browser again");
            self.give_up_sign_in();
            self.sign_in_problem = Some(SignInProblem::Browser);
            self.sign_in_muted = false;
            cx.notify();
        }
    }

    /// Cancels the attempt under way, when one is, and goes back to the sign-in screen with
    /// no failure line.
    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.sign_in_attempt.is_none() {
            return;
        }
        tracing::info!("the sign-in attempt was cancelled");
        self.give_up_sign_in();
        self.sign_in_problem = None;
        self.sign_in_muted = true;
        cx.notify();
    }

    /// Notes the catcher that ends this attempt's wait early.
    fn sign_in_got_catcher(&mut self, give_up: GiveUp, cx: &mut Context<Self>) {
        if let Some(attempt) = &mut self.sign_in_attempt {
            attempt.give_up = Some(give_up);
        }
        cx.notify();
    }

    /// Notes the sign-in page's address for this attempt.
    fn sign_in_got_url(&mut self, url: String, cx: &mut Context<Self>) {
        if let Some(attempt) = &mut self.sign_in_attempt {
            attempt.url = Some(url);
        }
        cx.notify();
    }

    /// Ends the attempt under way and gives it up.
    fn give_up_sign_in(&mut self) {
        let Some(attempt) = self.sign_in_attempt.take() else {
            return;
        };
        if let Some(give_up) = attempt.give_up {
            give_up.give_up();
        }
        drop(attempt.task);
    }

    /// Asks the server to sign out of Blank. Does nothing while a sign-out is already under
    /// way or while there is no connection to the server.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        if self.signing_out.is_some() {
            return;
        }
        if self.is_on_cloud() {
            self.cloud_sign_out(cx);
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        tracing::info!("signing out of Blank");
        let asked = link.call::<call::SignOut>(Nothing {});
        self.signing_out = Some(cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store: &mut Store, cx| store.signed_out(result, cx))
                .ok();
        }));
        cx.notify();
    }

    /// Signs out while the business is on Cloud: gives the refresh token back when the
    /// service can be reached, forgets the account, keeps `cloud.json` saying nobody is
    /// signed in, closes the line and shows the sign-in screen at once.
    fn cloud_sign_out(&mut self, cx: &mut Context<Self>) {
        let saved = self.leave_cloud_files();
        let kept = self.cloud.kept.take();
        let refresh = kept.as_ref().and_then(KeptAccount::refresh_token);
        let config = self.sign_in_service();
        let line = self.cloud.line.take();
        self.cloud.line_updates = None;
        self.cloud.line_notes = None;
        self.cloud.line_epoch += 1;
        self.generation += 1;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        self.cloud.home = Home::Cloud(None);
        self.cloud.workspace = None;
        self.cloud.ended = None;
        self.cloud.line_starting = false;
        self.cloud.line_trying_since = None;
        self.cloud.line_down_since = None;
        if let Some(kept) = &kept {
            kept.forget();
        }
        if let Some(folder) = &self.folder
            && let Err(error) = cloud::remember(folder, None)
        {
            tracing::warn!(reason = %error, "cloud.json could not be written");
        }
        self.cloud.kept = Some(self.fresh_kept());
        self.forget_workspace();
        self.phase = Phase::Opening;
        self.account = AccountStanding::SignedOut { failed: None };
        self.sign_in_problem = None;
        self.sign_in_muted = false;
        self.give_up_sign_in();
        if saved > 0 {
            cx.emit(StoreEvent::FilesInDownloads { count: saved });
        }
        cx.notify();
        if let Some(refresh) = refresh {
            cx.background_spawn(async move {
                blank_client::block_on(async move {
                    let service = Service::new(config.issuer, config.client);
                    if let Err(broken) = service.revoke(&refresh).await {
                        tracing::info!(?broken, "the refresh token could not be revoked");
                    }
                });
            })
            .detach();
        }
        let cleanup = cx.background_spawn(async move {
            drop(line);
        });
        self.signing_out = Some(cx.spawn(async move |this, cx| {
            cleanup.await;
            this.update(cx, |store, cx| {
                store.signing_out = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Takes the server's answer to signing out.
    fn signed_out(&mut self, result: anyhow::Result<Status>, cx: &mut Context<Self>) {
        self.signing_out = None;
        match result {
            Ok(status) => {
                tracing::info!("signed out of Blank");
                self.sign_in_problem = None;
                self.sign_in_muted = false;
                self.status(status, cx);
            }
            Err(_) => tracing::warn!("signing out could not be carried out"),
        }
        cx.notify();
    }

    /// Takes the server's answer to finishing the sign-in.
    fn sign_in_finished(&mut self, result: anyhow::Result<Status>, cx: &mut Context<Self>) {
        self.sign_in_attempt = None;
        match result {
            Ok(status) => {
                tracing::info!("the sign-in attempt finished");
                self.sign_in_problem = None;
                self.sign_in_muted = false;
                self.status(status, cx);
            }
            Err(_) => {
                tracing::warn!("the sign-in attempt's answer could not be read");
                self.sign_in_problem = Some(SignInProblem::DidNotFinish);
                self.sign_in_muted = false;
            }
        }
        cx.notify();
    }

    /// Takes why the attempt under way did not get through.
    fn sign_in_failed(&mut self, problem: SignInProblem, cx: &mut Context<Self>) {
        tracing::warn!("a sign-in attempt did not finish");
        self.give_up_sign_in();
        self.sign_in_problem = Some(problem);
        self.sign_in_muted = false;
        cx.notify();
    }

    /// Reads a list's columns and `limit` of its rows after the first `offset`, or with a
    /// `scope` those rows of that process. `None` while the workspace is not open.
    pub fn list_page(
        &self,
        id: &str,
        scope: Option<&str>,
        limit: u32,
        offset: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<ListPage>>> {
        let asked = RowsOf {
            list: id.to_string(),
            scope: scope.map(str::to_string),
            limit,
            offset,
            sort: None,
            search: None,
            filters: Vec::new(),
        };
        let page = self.open_link()?.call::<call::Rows>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads the workspace's pages, in the order the top bar shows them. `None` while the
    /// workspace is not open.
    pub fn pages(&self, cx: &App) -> Option<Task<anyhow::Result<Pages>>> {
        let asked = self.open_link()?.call::<call::Pages>(Nothing {});
        Some(cx.background_spawn(asked))
    }

    /// Reads one page of blocks. `None` while the workspace is not open; the answer
    /// itself is `None` when there is no such page.
    pub fn page(&self, id: &str, cx: &App) -> Option<Task<anyhow::Result<Option<Page>>>> {
        let found = self.open_link()?.call::<call::Page>(PageRef {
            page: id.to_string(),
        });
        Some(cx.background_spawn(async move { Ok(found.await?.page) }))
    }

    /// Reads one thing's sheet. `None` while the workspace is not open.
    pub fn sheet(&self, at: &SheetRef, cx: &App) -> Option<Task<anyhow::Result<Option<Sheet>>>> {
        let found = self.open_link()?.call::<call::Sheet>(at.clone());
        Some(cx.background_spawn(async move { Ok(found.await?.sheet) }))
    }

    /// Reads the stored values of one row, for the columns the origin declares.
    pub fn row(
        &self,
        row: RowRef,
        from: Origin,
        cx: &App,
    ) -> Option<Task<anyhow::Result<RowValues>>> {
        let asked = RowOf { row, from };
        let answer = self.open_link()?.call::<call::Row>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Offers the rows a link column a person edits can point at.
    pub fn options(
        &self,
        from: Origin,
        table: String,
        column: String,
        search: Option<String>,
        limit: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Options>>> {
        let asked = OptionsOf {
            from,
            table,
            column,
            search,
            limit,
        };
        let answer = self.open_link()?.call::<call::Options>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Changes rows by hand.
    pub fn change(
        &self,
        from: Origin,
        changes: Vec<Json>,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Changed>>> {
        let asked = HandChange { from, changes };
        let answer = self.open_link()?.call::<call::Change>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Takes a hand change back.
    pub fn undo_change(&self, change: i64, cx: &App) -> Option<Task<anyhow::Result<Changed>>> {
        let asked = ChangeRef { change };
        let answer = self.open_link()?.call::<call::UndoChange>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Reads a list's rows with a sort, a search and filters. `None` while the workspace
    /// is not open.
    pub fn list_find(
        &self,
        id: &str,
        scope: Option<&str>,
        limit: u32,
        offset: u32,
        query: ListQuery,
        cx: &App,
    ) -> Option<Task<anyhow::Result<ListPage>>> {
        let asked = RowsOf {
            list: id.to_string(),
            scope: scope.map(str::to_string),
            limit,
            offset,
            sort: query.sort,
            search: query.search,
            filters: query.filters,
        };
        let page = self.open_link()?.call::<call::Rows>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads a list's board rows, narrowed by a process, search words and filters. `None`
    /// while the workspace is not open.
    #[allow(clippy::too_many_arguments)]
    pub fn board(
        &self,
        id: &str,
        scope: Option<&str>,
        search: Option<&str>,
        filters: Vec<blank_core::Filter>,
        showing: Vec<(Option<String>, u32)>,
        include: Vec<Json>,
        cx: &App,
    ) -> Option<Task<anyhow::Result<BoardPage>>> {
        let asked = BoardOf {
            list: id.to_string(),
            scope: scope.map(str::to_string),
            search: search.map(str::to_string),
            filters,
            showing: showing
                .into_iter()
                .map(|(column, count)| BoardColumnShowing { column, count })
                .collect(),
            include,
            more: None,
        };
        let page = self.open_link()?.call::<call::Board>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads one column's next cards on a list's board, after the cards already shown.
    /// `None` while the workspace is not open.
    #[allow(clippy::too_many_arguments)]
    pub fn board_more(
        &self,
        id: &str,
        scope: Option<&str>,
        search: Option<&str>,
        filters: Vec<blank_core::Filter>,
        column: Option<String>,
        offset: u32,
        limit: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<BoardPage>>> {
        let asked = BoardOf {
            list: id.to_string(),
            scope: scope.map(str::to_string),
            search: search.map(str::to_string),
            filters,
            showing: Vec::new(),
            include: Vec::new(),
            more: Some(BoardColumnMore {
                column,
                offset,
                limit,
            }),
        };
        let page = self.open_link()?.call::<call::Board>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads a list's timeline rows, narrowed by a process, search words and filters,
    /// for a stretch of days from `first_day` to `last_day`, both included, when given,
    /// after `offset` rows. `None` while the workspace is not open.
    #[allow(clippy::too_many_arguments)]
    pub fn timeline(
        &self,
        id: &str,
        scope: Option<&str>,
        search: Option<&str>,
        filters: Vec<blank_core::Filter>,
        first_day: Option<&str>,
        last_day: Option<&str>,
        offset: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<TimelinePage>>> {
        let asked = TimelineOf {
            list: id.to_string(),
            scope: scope.map(str::to_string),
            search: search.map(str::to_string),
            filters,
            first_day: first_day.map(str::to_string),
            last_day: last_day.map(str::to_string),
            offset,
        };
        let page = self.open_link()?.call::<call::Timeline>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads a list's calendar items for a span of days, narrowed by a process, search
    /// words and filters. `None` while the workspace is not open.
    #[allow(clippy::too_many_arguments)]
    pub fn calendar(
        &self,
        id: &str,
        scope: Option<&str>,
        search: Option<&str>,
        filters: Vec<blank_core::Filter>,
        first_day: &str,
        last_day: &str,
        cx: &App,
    ) -> Option<Task<anyhow::Result<CalendarPage>>> {
        let asked = CalendarOf {
            list: id.to_string(),
            first_day: first_day.to_string(),
            last_day: last_day.to_string(),
            scope: scope.map(str::to_string),
            search: search.map(str::to_string),
            filters,
            showing: Vec::new(),
            include: Vec::new(),
            more: None,
        };
        let page = self.open_link()?.call::<call::Calendar>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads a list's calendar days, each with its true count and first items, narrowed
    /// by a process, search words and filters. `None` while the workspace is not open.
    #[allow(clippy::too_many_arguments)]
    pub fn calendar_days(
        &self,
        id: &str,
        scope: Option<&str>,
        search: Option<&str>,
        filters: Vec<blank_core::Filter>,
        showing: Vec<CalendarDayShowing>,
        include: Vec<Json>,
        first_day: &str,
        last_day: &str,
        cx: &App,
    ) -> Option<Task<anyhow::Result<CalendarPage>>> {
        let asked = CalendarOf {
            list: id.to_string(),
            first_day: first_day.to_string(),
            last_day: last_day.to_string(),
            scope: scope.map(str::to_string),
            search: search.map(str::to_string),
            filters,
            showing,
            include,
            more: None,
        };
        let page = self.open_link()?.call::<call::Calendar>(asked);
        Some(cx.background_spawn(page))
    }

    /// Reads one day's next items of a list's calendar, after the ones already shown.
    /// `None` while the workspace is not open.
    #[allow(clippy::too_many_arguments)]
    pub fn calendar_more(
        &self,
        id: &str,
        scope: Option<&str>,
        search: Option<&str>,
        filters: Vec<blank_core::Filter>,
        day: &str,
        offset: u32,
        limit: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<CalendarPage>>> {
        let asked = CalendarOf {
            list: id.to_string(),
            first_day: day.to_string(),
            last_day: day.to_string(),
            scope: scope.map(str::to_string),
            search: search.map(str::to_string),
            filters,
            showing: Vec::new(),
            include: Vec::new(),
            more: Some(CalendarDayMore {
                day: day.to_string(),
                offset,
                limit,
            }),
        };
        let page = self.open_link()?.call::<call::Calendar>(asked);
        Some(cx.background_spawn(page))
    }

    /// Keeps how a person arranged a list's columns for themselves. `None` while the
    /// workspace is not open.
    pub fn arrange(
        &self,
        list: &str,
        look: ListLook,
        cx: &App,
    ) -> Option<Task<anyhow::Result<blank_protocol::Arranged>>> {
        let asked = blank_protocol::Arrange {
            list: list.to_string(),
            look,
        };
        let answer = self.open_link()?.call::<call::Arrange>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Reads the different values of one shown column of a list, or its scope column, with
    /// their counts. `None` while the workspace is not open.
    pub fn values(
        &self,
        list: &str,
        column: &str,
        scope: Option<&str>,
        limit: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Values>>> {
        let asked = ValuesOf {
            list: list.to_string(),
            column: column.to_string(),
            scope: scope.map(str::to_string),
            limit,
        };
        let answer = self.open_link()?.call::<call::Values>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Runs an action a sheet or a page offers. `None` while the workspace is not open.
    pub fn act(
        &self,
        from: Origin,
        act: &str,
        input: Json,
        cx: &App,
    ) -> Option<Task<anyhow::Result<Changed>>> {
        let asked = Act {
            from,
            act: act.to_string(),
            input,
        };
        let answer = self.open_link()?.call::<call::Act>(asked);
        Some(cx.background_spawn(answer))
    }

    /// Sends a request for the AI with what the person typed and what they were looking at.
    /// Gives back the request's id, which the window learns how its work goes by, or the
    /// sentence to show when there is no server to send it to.
    pub fn say(
        &mut self,
        text: String,
        context: Vec<ContextItem>,
        spoken: bool,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let Some(link) = self.link.clone() else {
            return Err(if self.is_on_cloud() {
                RECONNECTING.to_string()
            } else {
                NOT_CONNECTED.to_string()
            });
        };
        let agent = self
            .chosen_ai()
            .map(str::to_string)
            .or_else(|| self.ai.as_ref().map(|standing| standing.adapter.clone()));
        let thread =
            thread_to_continue(self.conversation.as_ref(), agent.as_deref(), Instant::now());
        let request = new_request();
        let ask = Ask {
            request: request.clone(),
            text,
            context,
            thread,
            spoken,
        };
        let asked = async move {
            let mut ask = ask;
            let mut forgot = false;
            let result = match link.call::<call::Say>(ask.clone()).await {
                Err(error) if ask.thread.is_some() && unknown_conversation(&error) => {
                    tracing::info!(
                        thread = ask.thread,
                        "the server does not know the conversation, starting a new one"
                    );
                    forgot = true;
                    ask.thread = None;
                    link.call::<call::Say>(ask).await
                }
                other => other,
            };
            (result, forgot)
        };
        let keeps_ready = self.first_run() == Some(FirstRunStep::Ready);
        self.following.push(Follow {
            request: request.clone(),
            turn: None,
            told: None,
            asked_to_stop: false,
            agent,
        });
        if keeps_ready {
            self.changing_setup = Some(request.clone());
            cx.notify();
        }
        let named = request.clone();
        cx.spawn(async move |this, cx| {
            let (result, forgot) = asked.await;
            this.update(cx, |store: &mut Store, cx| {
                store.said(named, forgot, result, cx)
            })
            .ok();
        })
        .detach();
        Ok(request)
    }

    /// Asks the server to stop the turn this window's request became. The bar keeps its
    /// working look until the server says the turn is over.
    pub fn stop(&mut self, request: &str, cx: &mut Context<Self>) {
        let Some(follow) = self
            .following
            .iter_mut()
            .find(|follow| follow.request == request)
        else {
            return;
        };
        if follow.asked_to_stop {
            return;
        }
        follow.asked_to_stop = true;
        let turn = follow.turn;
        if let Some(turn) = turn {
            self.send_stop(turn, cx);
        }
    }

    /// Asks the server to stop every request a window is following.
    pub fn stop_all(&mut self, cx: &mut Context<Self>) {
        let turns: Vec<i64> = self
            .following
            .iter_mut()
            .filter_map(|follow| {
                if follow.asked_to_stop {
                    return None;
                }
                follow.asked_to_stop = true;
                follow.turn
            })
            .collect();
        for turn in turns {
            self.send_stop(turn, cx);
        }
    }

    /// Asks the server to stop a turn. The server's next status says when the turn is over.
    fn send_stop(&mut self, turn: i64, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        tracing::info!(turn, "asking the server to stop a turn");
        let asked = link.call::<call::Stop>(Halt { turn });
        cx.spawn(async move |_this, _cx| {
            if asked.await.is_err() {
                tracing::warn!(turn, "a stop could not be carried out");
            }
        })
        .detach();
    }

    /// Takes the server's answer to a request: the turn it became, or why it was not taken.
    /// `forgot` says the server did not know the conversation the request asked to go on in.
    fn said(
        &mut self,
        request: String,
        forgot: bool,
        result: anyhow::Result<Asked>,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self
            .following
            .iter()
            .position(|follow| follow.request == request)
        else {
            return;
        };
        if forgot {
            self.conversation = None;
        }
        match result {
            Ok(asked) => {
                let agent = self.following[at].agent.clone();
                self.following[at].turn = Some(asked.turn);
                self.conversation = Some(Conversation {
                    thread: asked.thread,
                    agent,
                    at: Instant::now(),
                });
                tracing::info!(turn = asked.turn, "a request became a turn");
                if self.following[at].asked_to_stop {
                    self.send_stop(asked.turn, cx);
                }
                self.tell_follows(cx);
            }
            Err(error) if error.downcast_ref::<Failure>().is_some() => {
                let follow = self.following.remove(at);
                let reason = error
                    .downcast_ref::<Failure>()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("{error:#}"));
                tracing::warn!("a request could not be sent");
                if self.changing_setup.as_deref() == Some(request.as_str()) {
                    self.changing_setup = None;
                    cx.notify();
                }
                cx.emit(StoreEvent::Refused {
                    request: follow.request,
                    reason,
                });
            }
            Err(_) => {
                let follow = self.following.remove(at);
                tracing::warn!("a request was lost with the connection");
                if self.changing_setup.as_deref() == Some(request.as_str()) {
                    self.changing_setup = None;
                    cx.notify();
                }
                cx.emit(StoreEvent::Lost {
                    request: follow.request,
                });
            }
        }
    }

    /// Tells each window following a turn how the turn stands now, once per change.
    fn tell_follows(&mut self, cx: &mut Context<Self>) {
        let mut told = Vec::new();
        let mut finished = Vec::new();
        let conversation = self
            .conversation
            .as_ref()
            .map(|conversation| conversation.thread);
        let mut ended = false;
        let mut changed_setup = false;
        for follow in &mut self.following {
            let Some(id) = follow.turn else {
                continue;
            };
            let Some(now) = self.turns.iter().find(|known| known.id == id).cloned() else {
                continue;
            };
            if follow.told.as_ref() == Some(&now) {
                continue;
            }
            follow.told = Some(now.clone());
            if now.state.is_over() {
                finished.push(follow.request.clone());
                if self.changing_setup.as_deref() == Some(follow.request.as_str()) {
                    changed_setup = true;
                }
                if conversation == Some(now.thread) {
                    ended = true;
                }
            }
            told.push((follow.request.clone(), now));
        }
        for (request, turn) in told {
            cx.emit(StoreEvent::Turn { request, turn });
        }
        self.following
            .retain(|follow| !finished.contains(&follow.request));
        if changed_setup {
            self.changing_setup = None;
            cx.notify();
        }
        if ended && let Some(conversation) = self.conversation.as_mut() {
            conversation.at = Instant::now();
        }
    }

    /// Approves a prepared row, then reads the workspace again.
    pub fn approve(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(link) = self.open_link().cloned() else {
            return;
        };
        let asked = link.call::<call::Approve>(Decision { proposal: id });
        self.write("approve", id, asked, cx).detach();
    }

    /// Approves every row on Today that waits or needs a look, oldest first, one after the
    /// other. Stops at the first one that did not end approved, and reads the workspace again
    /// at the end. Does nothing while an earlier call is under way or while there is no
    /// connection.
    pub fn approve_all(&mut self, cx: &mut Context<Self>) {
        if self.approving_all.is_some() {
            return;
        }
        let Some(link) = self.open_link().cloned() else {
            return;
        };
        let mut ids: Vec<i64> = self
            .today
            .iter()
            .filter(|item| item.asks())
            .map(|item| item.id)
            .collect();
        ids.sort_unstable();
        // A read that started before these decisions would show the rows as they were.
        self.reading = None;
        tracing::info!(count = ids.len(), "approving the rows that wait");
        self.approving_all = Some(cx.spawn(async move |this, cx| {
            for id in ids {
                let asked = link.call::<call::Approve>(Decision { proposal: id });
                match asked.await {
                    Ok(Decided { done: true, .. }) => {}
                    Ok(Decided { done: false, .. }) => {
                        tracing::warn!(id, "the workspace refused a decision");
                        break;
                    }
                    Err(_) => {
                        tracing::error!(id, "a decision could not be carried out");
                        break;
                    }
                }
            }
            this.update(cx, |store: &mut Store, cx| store.approved_all(cx))
                .ok();
        }));
        cx.notify();
    }

    /// Takes that approving every waiting row is over, and reads the workspace again.
    fn approved_all(&mut self, cx: &mut Context<Self>) {
        self.approving_all = None;
        self.read(cx);
        cx.notify();
    }

    /// Whether every waiting row on Today is being approved.
    pub fn is_approving_all(&self) -> bool {
        self.approving_all.is_some()
    }

    /// Takes an approval back, then reads the workspace again.
    pub fn undo(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(link) = self.open_link().cloned() else {
            return;
        };
        let asked = link.call::<call::Undo>(Decision { proposal: id });
        self.write("undo", id, asked, cx).detach();
    }

    /// Takes a row on Today off it for good, then reads the workspace again. `None` while
    /// the workspace is not open. The answer says whether it was done, or why it was
    /// refused.
    pub fn withdraw(
        &mut self,
        id: i64,
        cx: &mut Context<Self>,
    ) -> Option<Task<anyhow::Result<Decided>>> {
        let link = self.open_link()?.clone();
        let asked = link.call::<call::Withdraw>(Decision { proposal: id });
        Some(self.write("withdraw", id, asked, cx))
    }

    pub(crate) fn write(
        &mut self,
        what: &'static str,
        id: i64,
        work: impl Future<Output = anyhow::Result<Decided>> + 'static,
        cx: &mut Context<Self>,
    ) -> Task<anyhow::Result<Decided>> {
        let world = self.begin_write();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            log_decision(what, id, &result);
            this.update(cx, |store: &mut Store, cx| store.end_write(world, cx))
                .ok();
            result
        })
    }

    /// Counts a decision that is under way. Gives the workspace it is made in.
    pub(crate) fn begin_write(&mut self) -> u64 {
        self.writes += 1;
        // A read that started before this decision would show the row as it was.
        self.reading = None;
        self.world
    }

    /// Takes that a decision is over, and reads the workspace again.
    pub(crate) fn end_write(&mut self, world: u64, cx: &mut Context<Self>) {
        // Those of a workspace that was left are not counted any more.
        if self.world == world {
            self.writes -= 1;
            self.read(cx);
        }
    }

    /// Whether a read or a decision is still under way.
    pub fn is_busy(&self) -> bool {
        self.reading.is_some() || self.writes > 0 || self.approving_all.is_some()
    }

    /// Whether the server is looking again at how the AI stands.
    pub fn is_looking(&self) -> bool {
        self.looking.is_some()
    }

    /// Whether the sign-in page of the AI's set-up waits for a pasted code.
    pub fn ai_code_needed(&self) -> bool {
        self.code_needed
    }
    /// Whether a pasted code is on its way to the server.
    pub fn ai_code_sending(&self) -> bool {
        self.code_sending
    }
    /// Whether a pasted code was sent for the sign-in page that waits.
    pub fn ai_code_sent(&self) -> bool {
        self.code_sent
    }
    /// Whether the sign-in page's port is taken and there is no other page to open.
    pub fn ai_page_blocked(&self) -> bool {
        self.page_blocked
    }
    /// Hands the waiting AI's program the code a person pasted.
    pub fn send_ai_code(&mut self, code: String, cx: &mut Context<Self>) {
        if !self.code_needed || self.code_sending || self.code_sent || code.is_empty() {
            return;
        }
        let Some(link) = self.link.clone() else {
            return;
        };
        self.code_sending = true;
        let asked = link.call::<call::AiCodeSubmit>(AiCode { code });
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |store: &mut Store, cx| store.code_done(result, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }
    /// Takes the server's answer to a pasted code.
    fn code_done(&mut self, result: anyhow::Result<Nothing>, cx: &mut Context<Self>) {
        self.code_sending = false;
        match result {
            Ok(_) => {
                if self.code_needed {
                    self.code_sent = true;
                }
            }
            Err(_) => tracing::warn!("the AI's sign-in code was not accepted"),
        }
        cx.notify();
    }
    /// Tries to listen on the sign-in page's port again.
    pub fn retry_setup_page(&mut self, cx: &mut Context<Self>) {
        if !self.page_blocked {
            return;
        }
        let Some(page) = self.followed_page.clone() else {
            return;
        };
        self.end_followed_page();
        self.follow_page(page, cx);
    }
    /// Notes what changed about the AI's sign-in page and set-up step.
    fn setup_page_changed(&mut self, previous: &AiSetup, cx: &mut Context<Self>) {
        if self.setup.step.is_some() {
            self.set_up_stepped = true;
        }
        if self.setup.step.is_none() && self.set_up_stepped {
            self.set_up_stepped = false;
            self.asked_set_up = false;
            self.end_followed_page();
        }
        if self.asked_set_up
            && self.setup.step.is_none()
            && self.setting_up.is_none()
            && (self.setup.failed.is_some()
                || self
                    .ai
                    .as_ref()
                    .is_some_and(|ai| ai.state == AiState::Ready))
        {
            self.forget_setup_asking();
        }
        if previous.page != self.setup.page {
            if self.setup.page.is_none() {
                self.end_followed_page();
            } else if self.asked_set_up
                && let Some(page) = self.setup.page.clone()
            {
                self.follow_page(page, cx);
            }
        }
    }
    /// Forgets that this app asked for the set-up, and stops following its sign-in page.
    fn forget_setup_asking(&mut self) {
        self.asked_set_up = false;
        self.end_followed_page();
    }
    /// Stops following the sign-in page, ends its catcher and hides the code box.
    fn end_followed_page(&mut self) {
        self.followed_page = None;
        if let Some(give_up) = self.page_catcher.take() {
            give_up.give_up();
        }
        self.page_task = None;
        self.code_needed = false;
        self.code_sending = false;
        self.code_sent = false;
        self.page_blocked = false;
    }
    /// Follows `page` the way a person's browser needs: listens on `back` first when there
    /// is one, opens the page in the browser, and shows the code box when one is needed.
    fn follow_page(&mut self, page: SignInPage, cx: &mut Context<Self>) {
        self.followed_page = Some(page.clone());
        self.code_needed = false;
        self.code_sending = false;
        self.code_sent = false;
        self.page_blocked = false;
        if let Some(port) = page.back {
            match PageCatcher::start(port) {
                Ok(catcher) => {
                    let give_up = catcher.give_up();
                    self.page_catcher = Some(give_up);
                    let Some(link) = self.link.clone() else {
                        return;
                    };
                    let open = page.open.clone();
                    self.page_task = Some(cx.spawn(async move |_this, cx| {
                        if cx
                            .background_spawn(async move { open_in_browser(&open) })
                            .await
                            .is_err()
                        {
                            tracing::warn!("the AI's sign-in page could not be opened");
                        }
                        let (said, heard) = mpsc::channel();
                        let spawned = std::thread::Builder::new()
                            .name("blank-ai-sign-in".to_string())
                            .spawn(move || {
                                said.send(catcher.wait()).ok();
                            });
                        if spawned.is_err() {
                            return;
                        }
                        let came = loop {
                            match heard.try_recv() {
                                Ok(came) => break came,
                                Err(mpsc::TryRecvError::Empty) => {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(20))
                                        .await;
                                }
                                Err(mpsc::TryRecvError::Disconnected) => return,
                            }
                        };
                        let Some(came) = came else {
                            return;
                        };
                        let target = came.target().to_string();
                        let result = link.call::<call::AiCameBack>(AiBack { target }).await;
                        came.answer(result.is_ok());
                    }));
                }
                Err(_) => {
                    if let Some(typed) = page.typed.clone() {
                        self.code_needed = true;
                        cx.background_spawn(async move {
                            if open_in_browser(&typed).is_err() {
                                tracing::warn!("the AI's sign-in page could not be opened");
                            }
                        })
                        .detach();
                    } else {
                        self.page_blocked = true;
                    }
                }
            }
        } else {
            self.code_needed = true;
            let open = page.open.clone();
            cx.background_spawn(async move {
                if open_in_browser(&open).is_err() {
                    tracing::warn!("the AI's sign-in page could not be opened");
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// Whether the server was asked to set the AI up and has not answered yet.
    pub fn is_setting_up(&self) -> bool {
        self.setting_up.is_some()
    }

    /// Whether the server was asked to stop setting the AI up and has not answered yet.
    pub fn is_stopping_set_up(&self) -> bool {
        self.stopping_set_up.is_some()
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// Takes the app's own server and any start still on its way out of the store, and
    /// forgets its connection, so the caller can stop it off the window's thread.
    pub(crate) fn take_closer(&mut self) -> StoreCloser {
        self.generation += 1;
        self._watching = None;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        self.reading = None;
        self.looking = None;
        self.picking_ai = None;
        self.setting_up = None;
        self.stopping_set_up = None;
        self.approving_all = None;
        self.signing_out = None;
        self.setup = AiSetup::default();
        self.end_followed_page();
        self.following.clear();
        self.changing_setup = None;
        self.conversation = None;
        StoreCloser {
            server: self.server.take(),
            starting: self.starting.take(),
        }
    }

    /// Stops the app's own server, which stops the database. Blocks for about a second, and
    /// for a few more when the server is still starting: it is waited for, so that it is not
    /// left running.
    pub fn close(&mut self) {
        crate::cloud_file::finish_for_quit(Duration::from_secs(5));
        self.cloud.line_epoch += 1;
        self.cloud.line_updates = None;
        self.cloud.line_notes = None;
        if let Some(line) = self.cloud.line.take() {
            std::thread::Builder::new()
                .name("blank-line-close".to_string())
                .spawn(move || drop(line))
                .ok();
        }
        self.reading = None;
        self.looking = None;
        self.picking_ai = None;
        self.setting_up = None;
        self.stopping_set_up = None;
        self.approving_all = None;
        self.setup = AiSetup::default();
        self.asked_set_up = false;
        self.set_up_stepped = false;
        self.end_followed_page();
        self.ai_allowed = true;
        self.admin = true;
        self.give_up_sign_in();
        self.sign_in_problem = None;
        self.sign_in_muted = false;
        self.signing_out = None;
        self.account = AccountStanding::NotAsked;
        self.mail_state.clear();
        self.whatsapp_state.clear();
        self.today_reading = Default::default();
        self.following.clear();
        self.changing_setup = None;
        self.conversation = None;
        self.generation += 1;
        self._watching = None;
        self._hearing = None;
        self.link = None;
        self.ready = false;
        if let Some(starting) = self.starting.take()
            && let Ok(Ok(started)) = starting.recv_timeout(STARTING_WAIT)
        {
            self.server = Some(started.server);
        }
        if let Some(mut server) = self.server.take() {
            if server.stop() {
                tracing::info!("the workspace is closed");
            } else {
                tracing::error!("the Blank server did not stop by itself");
            }
        }
    }

    /// The store every window shares, once `open_shared` has run.
    pub fn shared(cx: &App) -> Option<Entity<Store>> {
        cx.try_global::<SharedStore>()
            .map(|shared| shared.0.clone())
    }
}

impl Store {
    /// The AI's model and effort as the workspace keeps them, with the choices its adapter
    /// offers and the server's version. `None` while the workspace is not open.
    pub fn settings(&self, cx: &App) -> Option<Task<anyhow::Result<blank_core::Settings>>> {
        let link = self.open_link()?.clone();
        Some(cx.background_spawn(async move { link.call::<call::Settings>(Nothing {}).await }))
    }

    /// Keeps the AI's chosen model and effort and gives the settings back. `None` while the
    /// workspace is not open.
    pub fn set_ai(
        &self,
        choice: blank_core::AiChoice,
        cx: &App,
    ) -> Option<Task<anyhow::Result<blank_core::Settings>>> {
        let link = self.open_link()?.clone();
        Some(cx.background_spawn(async move { link.call::<call::SetAi>(choice).await }))
    }

    /// Reads the history of one row, as a sheet declares it. `None` while the workspace is
    /// not open.
    pub fn history(
        &self,
        row: RowRef,
        from: Origin,
        limit: u32,
        offset: u32,
        cx: &App,
    ) -> Option<Task<anyhow::Result<blank_protocol::History>>> {
        let asked = blank_protocol::HistoryOf {
            row,
            from,
            limit,
            offset,
        };
        let link = self.open_link()?.clone();
        Some(cx.background_spawn(async move { link.call::<call::History>(asked).await }))
    }
}

/// Writes down when a decision was not carried out.
pub(crate) fn log_decision(what: &'static str, id: i64, result: &anyhow::Result<Decided>) {
    match result {
        Ok(decided) if decided.done => {}
        Ok(_) => tracing::warn!(what, id, "the workspace refused a decision"),
        Err(error) => {
            tracing::error!(what, id, reason = %format!("{error:#}"), "a decision could not be carried out")
        }
    }
}

/// The conversation the next request goes on in, or `None` when it starts a new one. A
/// conversation goes on while the AI is still the one it started with and its last request
/// was not more than half an hour ago.
fn thread_to_continue(
    conversation: Option<&Conversation>,
    agent: Option<&str>,
    now: Instant,
) -> Option<i64> {
    let conversation = conversation?;
    if conversation.agent.as_deref() != agent {
        return None;
    }
    if now.saturating_duration_since(conversation.at) > CONVERSATION_REST {
        return None;
    }
    Some(conversation.thread)
}

/// Whether a failure says that the server does not know the conversation a request named.
fn unknown_conversation(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Failure>().is_some_and(|failure| {
        failure.code == code::FAILED && failure.message.starts_with("there is no thread ")
    })
}

/// The step of the first run a workspace is on, by what the store holds.
fn first_run_step(
    phase: &Phase,
    fresh: bool,
    lists: &[ListSummary],
    today: &[TodayItem],
    turns: &[Turn],
    ai: Option<&AiStanding>,
) -> Option<FirstRunStep> {
    let ai_ready = ai.is_some_and(|ai| ai.state == AiState::Ready);
    let after_connecting = |ready| {
        if ready {
            FirstRunStep::Describe
        } else {
            FirstRunStep::Connect
        }
    };
    match phase {
        Phase::Failed(_) => None,
        Phase::Opening | Phase::Restarting => {
            if !fresh {
                return None;
            }
            Some(after_connecting(ai_ready))
        }
        Phase::Open => {
            if !lists.is_empty() || today.iter().any(|item| item.state == ItemState::Approved) {
                return None;
            }
            let building = turns
                .last()
                .is_some_and(|turn| matches!(turn.state, TurnState::Queued | TurnState::Running));
            if building {
                return Some(FirstRunStep::Build);
            }
            if today.iter().any(TodayItem::asks) {
                return Some(FirstRunStep::Ready);
            }
            Some(after_connecting(ai_ready))
        }
    }
}

/// Whether the workspace had no database before this start of the app. A workspace keeps its
/// database in `<workspace folder>/data`.
fn workspace_is_new(state_dir: Option<&PathBuf>) -> bool {
    let folder = match state_dir {
        Some(folder) => Some(folder.clone()),
        None => default_workspace_folder(),
    };
    folder.is_some_and(|folder| !folder.join("data").exists())
}

/// The workspace folder the server uses when the app was given none: Blank's data folder
/// under the computer's app data, then `workspace`.
fn default_workspace_folder() -> Option<PathBuf> {
    data_folder().map(|folder| folder.join(APP_ID).join("workspace"))
}

/// The folder the workspace keeps its state in: `BLANK_STATE_DIR` when it names one,
/// otherwise Blank's normal workspace folder. `None` when the computer has no app data
/// folder.
pub fn state_folder() -> Option<PathBuf> {
    non_empty_var("BLANK_STATE_DIR")
        .map(PathBuf::from)
        .or_else(default_workspace_folder)
}

/// The folder speech language packs live in: `voice` inside the state folder when
/// `BLANK_STATE_DIR` is set, else beside the workspace under the app's data folder.
pub fn voice_folder() -> Option<PathBuf> {
    if let Some(folder) = non_empty_var("BLANK_STATE_DIR") {
        return Some(PathBuf::from(folder).join("voice"));
    }
    data_folder().map(|folder| folder.join(APP_ID).join("voice"))
}

/// The computer's folder for app data. This follows the rule in `blank_db::DbConfig::for_app`,
/// which `blank` cannot call because it does not depend on `blank_db` and `blank_server` does
/// not give it out.
fn data_folder() -> Option<PathBuf> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        non_empty_var("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    }
    #[cfg(target_os = "windows")]
    {
        non_empty_var("APPDATA").map(PathBuf::from)
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
    {
        let xdg = non_empty_var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute());
        xdg.or_else(|| non_empty_var("HOME").map(|home| PathBuf::from(home).join(".local/share")))
    }
}

/// An environment variable's value when it is set and not empty.
fn non_empty_var(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

/// `bytes` written as base64, for a picture's PNG sent to the server.
fn png_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        text.push(TABLE[(first >> 2) as usize] as char);
        text.push(TABLE[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            text.push(TABLE[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        } else {
            text.push('=');
        }
        if chunk.len() > 2 {
            text.push(TABLE[(third & 0x3f) as usize] as char);
        } else {
            text.push('=');
        }
    }
    text
}

/// Makes an id for a request: random letters and digits, so it will not repeat.
fn new_request() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

/// Why a Cloud sign-in attempt did not get through, from the sign-in service's refusal.
fn cloud_sign_in_broken(broken: Broken) -> SignInProblem {
    match broken {
        Broken::Unreachable => SignInProblem::Unreachable,
        Broken::Refused | Broken::InvalidGrant => SignInProblem::DidNotFinish,
    }
}

/// Why a Cloud sign-in attempt could not ask the Cloud service about the account.
fn cloud_sign_in_error(error: CloudError) -> SignInProblem {
    match error {
        CloudError::Unreachable
        | CloudError::Starting { .. }
        | CloudError::SlowDown { .. }
        | CloudError::Other => SignInProblem::Unreachable,
        CloudError::SignInAgain | CloudError::NoWorkspace | CloudError::Closed => {
            SignInProblem::DidNotFinish
        }
    }
}

/// Starts the app's own server and connects to it. Blocks for a moment.
fn start_server(setup: Setup) -> anyhow::Result<Started> {
    // The server is this same program, started with another argument.
    let program = std::env::current_exe().context("find the Blank program")?;
    let server = LocalServer::start(&program, setup)?;
    let (link, notices) = server.connect()?;
    Ok(Started {
        server,
        link,
        notices,
    })
}

/// Opens the app's own workspace, shares it with every window and closes it when the app quits.
pub fn open_shared(cx: &mut App, sign_in: Option<SignInService>) {
    // `BLANK_STATE_DIR` names another folder than the normal one.
    let state_dir = std::env::var_os("BLANK_STATE_DIR")
        .filter(|state_dir| !state_dir.is_empty())
        .map(PathBuf::from);
    let store = Store::open_with(state_dir, None, None, sign_in, cx);
    cx.set_global(SharedStore(store.clone()));
    cx.on_app_quit(move |cx| {
        store.update(cx, |store, _| store.close());
        async {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use blank_protocol::SignInFailure;

    use super::*;

    /// A Today row in the given state.
    fn row(id: i64, state: ItemState) -> TodayItem {
        TodayItem {
            id,
            state,
            name: String::new(),
            about: None,
            meta: String::new(),
            plan: String::new(),
            done: None,
            amount: None,
            count: None,
            approved: None,
            refused: None,
            proof: None,
            step: None,
            for_good: false,
            at: None,
            again: false,
            tour: Vec::new(),
            email: None,
            lines: Vec::new(),
        }
    }

    /// A turn in the given state.
    fn turn(id: i64, state: TurnState) -> Turn {
        Turn {
            id,
            thread: 1,
            state,
            started: None,
            quiet: None,
            steps: Vec::new(),
            preview: None,
            activity: None,
            summary: None,
            failure: None,
            error: None,
        }
    }

    /// How the AI stands with the given state.
    fn ai(state: AiState) -> AiStanding {
        AiStanding {
            adapter: "stand-in".to_string(),
            name: "Stand-in".to_string(),
            state,
            version: None,
            sign_in: None,
            setup_page: None,
        }
    }

    /// One list in the workspace.
    fn list() -> ListSummary {
        ListSummary {
            id: "list".to_string(),
            name: "List".to_string(),
            count: None,
            aside: None,
            scopes: Vec::new(),
            tiles: Vec::new(),
            views: Vec::new(),
            group: None,
            order: None,
        }
    }

    /// The first-run step for the given state.
    fn step(
        phase: &Phase,
        fresh: bool,
        lists: &[ListSummary],
        today: &[TodayItem],
        turns: &[Turn],
        ai: Option<&AiStanding>,
    ) -> Option<FirstRunStep> {
        first_run_step(phase, fresh, lists, today, turns, ai)
    }

    #[test]
    fn first_run_follows_the_workspace_state() {
        let ready = ai(AiState::Ready);
        let not_ready = ai(AiState::NotSignedIn);
        let opening = Phase::Opening;
        let open = Phase::Open;
        let failed = Phase::Failed("could not open".to_string());

        // A workspace that could not be opened is on no step.
        assert_eq!(step(&failed, true, &[], &[], &[], Some(&ready)), None);
        assert_eq!(
            step(
                &failed,
                false,
                &[],
                &[row(1, ItemState::Waiting)],
                &[],
                Some(&ready)
            ),
            None
        );

        // While opening, only a fresh workspace is on a step.
        assert_eq!(step(&opening, false, &[], &[], &[], Some(&ready)), None);
        assert_eq!(step(&opening, false, &[], &[], &[], None), None);
        assert_eq!(
            step(&opening, true, &[], &[], &[], Some(&ready)),
            Some(FirstRunStep::Describe)
        );
        assert_eq!(
            step(&opening, true, &[], &[], &[], Some(&not_ready)),
            Some(FirstRunStep::Connect)
        );
        assert_eq!(
            step(&opening, true, &[], &[], &[], None),
            Some(FirstRunStep::Connect)
        );

        // An open workspace with a list, or an approved row, is past the first run.
        assert_eq!(
            step(
                &open,
                false,
                &[list()],
                &[row(1, ItemState::Waiting)],
                &[turn(1, TurnState::Running)],
                Some(&ready)
            ),
            None
        );
        assert_eq!(
            step(
                &open,
                false,
                &[],
                &[row(1, ItemState::Approved)],
                &[turn(1, TurnState::Running)],
                Some(&ready)
            ),
            None
        );

        // Queued or running newest work builds, even with rows waiting.
        let waiting = [row(1, ItemState::Waiting)];
        assert_eq!(
            step(
                &open,
                false,
                &[],
                &waiting,
                &[turn(1, TurnState::Queued)],
                Some(&ready)
            ),
            Some(FirstRunStep::Build)
        );
        assert_eq!(
            step(
                &open,
                false,
                &[],
                &waiting,
                &[turn(1, TurnState::Running)],
                Some(&ready)
            ),
            Some(FirstRunStep::Build)
        );

        // Only the newest turn decides whether the AI is building.
        let turns = [turn(1, TurnState::Running), turn(2, TurnState::Completed)];
        assert_eq!(
            step(&open, false, &[], &waiting, &turns, Some(&ready)),
            Some(FirstRunStep::Ready)
        );
        let turns = [turn(1, TurnState::Completed), turn(2, TurnState::Failed)];
        assert_eq!(
            step(&open, false, &[], &[], &turns, Some(&ready)),
            Some(FirstRunStep::Describe)
        );

        // A row that waits or needs a look is ready to approve.
        assert_eq!(
            step(
                &open,
                false,
                &[],
                &[row(1, ItemState::Waiting)],
                &[],
                Some(&ready)
            ),
            Some(FirstRunStep::Ready)
        );
        assert_eq!(
            step(
                &open,
                false,
                &[],
                &[row(1, ItemState::NeedsLook)],
                &[],
                None
            ),
            Some(FirstRunStep::Ready)
        );

        // Rows that do not ask for a decision do not make it ready.
        let quiet = [row(1, ItemState::Held), row(2, ItemState::Failed)];
        assert_eq!(
            step(&open, false, &[], &quiet, &[], Some(&ready)),
            Some(FirstRunStep::Describe)
        );
        assert_eq!(
            step(&open, false, &[], &quiet, &[], Some(&not_ready)),
            Some(FirstRunStep::Connect)
        );
        assert_eq!(
            step(&open, false, &[], &[], &[], None),
            Some(FirstRunStep::Connect)
        );

        // A fresh workspace that is already open follows the same open rules.
        assert_eq!(
            step(&open, true, &[], &[], &[], Some(&ready)),
            Some(FirstRunStep::Describe)
        );
    }

    #[test]
    fn a_change_from_the_ready_screen_keeps_it_until_its_turn_is_over() {
        let mut store = Store::empty(Phase::Open);
        store.ai = Some(ai(AiState::Ready));
        store.today = vec![row(1, ItemState::Waiting)];
        store.turns = vec![turn(1, TurnState::Running)];
        assert_eq!(store.first_run(), Some(FirstRunStep::Build));
        store.changing_setup = Some("request".to_string());
        assert_eq!(store.first_run(), Some(FirstRunStep::Ready));
        store.changing_setup = None;
        assert_eq!(store.first_run(), Some(FirstRunStep::Build));
        assert!(!store.is_changing_setup());

        let mut preview = Store::empty(Phase::Open);
        preview.preview = true;
        assert_eq!(preview.first_run(), None);
    }

    #[test]
    fn the_sign_in_screen_follows_the_account_standing() {
        let mut store = Store::empty(Phase::Opening);
        assert_eq!(store.sign_in_screen(), None);

        store.account = AccountStanding::SignedIn {
            email: Some("owner@example.com".to_string()),
            name: None,
        };
        assert_eq!(store.sign_in_screen(), None);

        store.account = AccountStanding::SignedOut { failed: None };
        assert_eq!(
            store.sign_in_screen(),
            Some(SignInScreen::SignIn { problem: None })
        );

        store.account = AccountStanding::SignedOut {
            failed: Some(SignInFailure::Refused),
        };
        assert_eq!(
            store.sign_in_screen(),
            Some(SignInScreen::SignIn {
                problem: Some(SignInProblem::DidNotFinish),
            })
        );
        store.sign_in_muted = true;
        assert_eq!(
            store.sign_in_screen(),
            Some(SignInScreen::SignIn { problem: None })
        );
        store.sign_in_muted = false;

        store.account = AccountStanding::SignedOut {
            failed: Some(SignInFailure::OtherOwner {
                email: Some("owner@example.com".to_string()),
            }),
        };
        assert_eq!(
            store.sign_in_screen(),
            Some(SignInScreen::SignIn {
                problem: Some(SignInProblem::OtherOwner {
                    email: Some("owner@example.com".to_string()),
                }),
            })
        );
    }

    #[test]
    fn a_conversation_goes_on_until_it_rests_for_half_an_hour_or_the_ai_changes() {
        let now = Instant::now();
        let fresh = Conversation {
            thread: 7,
            agent: Some("claude".to_string()),
            at: now - Duration::from_secs(60),
        };
        // With no conversation, the request starts one.
        assert_eq!(thread_to_continue(None, Some("claude"), now), None);
        // With the same AI, it goes on in the same conversation.
        assert_eq!(
            thread_to_continue(Some(&fresh), Some("claude"), now),
            Some(7)
        );
        // With another AI, or none named, it starts a new one.
        assert_eq!(thread_to_continue(Some(&fresh), Some("other"), now), None);
        assert_eq!(thread_to_continue(Some(&fresh), None, now), None);
        // Exactly half an hour later it still goes on, and after that it starts anew.
        let boundary = Conversation {
            thread: 7,
            agent: Some("claude".to_string()),
            at: now - CONVERSATION_REST,
        };
        assert_eq!(
            thread_to_continue(Some(&boundary), Some("claude"), now),
            Some(7)
        );
        let rested = Conversation {
            at: now - CONVERSATION_REST - Duration::from_secs(1),
            ..boundary
        };
        assert_eq!(thread_to_continue(Some(&rested), Some("claude"), now), None);
    }
}
