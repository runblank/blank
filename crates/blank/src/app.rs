use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use blank_core::{
    APP_ID, APP_NAME, AiSetup, AiStanding, AiState, BoardCard, FailedSetup, FieldKind, ItemState,
    Json, JsonMap, Open, Origin, Place, SetupFailure as CoreSetupFailure,
    SetupStep as CoreSetupStep, SheetRef, TodayItem, Turn, TurnFailure, TurnState, Workspace,
    WorkspaceSession,
};
use blank_protocol::{AccountStanding, Changed, ContextItem, MailFolder, MailStanding, Mailbox};
use blank_theme::ActiveTheme;
use blank_ui::{
    BackLink, Button, HeaderScope, StepState, TextStyles, Toast, ToastEvent, ToastHolder,
    ToastTone, TopBar, TopBarBounds, TopBarMark, TopBarNotice, TopBarStep, UI_FONT, ViewHeader,
    WorkingRing, WorkingRingSize,
    motion::{Appear, Leave, OPEN, QUICK, Side},
    ui_font_features,
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, ElementId, Entity, ExternalPaths, FocusHandle,
    Focusable, FontWeight, Global, KeyDownEvent, Menu, MenuItem, PathPromptOptions, Pixels,
    Stateful, StyleRefinement, Subscription, SystemMenuType, SystemNotification, Task,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions, canvas, deferred, div, point,
    prelude::*, px, relative, size,
};

use crate::{
    actions::{
        CloseWindow, Dismiss, FocusListSearch, FocusNext, FocusPrev, MoveDown, MovePageDown,
        MovePageUp, MoveToFirst, MoveToLast, MoveUp, NewExcelFile, NewPdf, NewWindow, NewWordFile,
        OpenFile, OpenRow, OpenSettings, PasteInBar, Quit, UndoHandChange,
    },
    attention,
    bar::{Bar, BarEvent},
    cloud::{CloudNotice, CloudOpening, EndedReason},
    ended::{EndedEvent, EndedView},
    file_view::{FileEvent, FilePreview, FileView},
    first_run::{
        BuildFoot, ChoiceRow, ChooseAction, ChooseState, ConnectState, DESCRIBE_HINT,
        FirstRunEvent, FirstRunRow, FirstRunRowState, FirstRunScreen, FirstRunView, PaneContent,
        ReadyAnswer,
    },
    list::{ListEvent, ListNotice, ListView, page_count},
    list_choices::{FindBook, ListChoices, MatchingCell, matching_words, view_changed},
    mail_connect::MailConnectView,
    mail_view::{MailView, MailViewEvent},
    mail_write::{MailDraft, MailWriteEvent, MailWriteView},
    moving::{MovingEvent, MovingFailure, MovingState, MovingStep, MovingView},
    page::{PageEvent, PageView},
    plan::{CloudPlan, PaymentState, Prices, UpgradeState},
    restore::{
        self, CopyDisplay, CopyDownload, CopyProblem, CopyTarget, DataState, DownloadPurpose,
    },
    room::Room,
    scheduled::ScheduledView,
    settings::{
        AccountDetails, AiDetails, CodeBox, SettingsEvent, SettingsPart, SettingsValues,
        SettingsView, SetupFailure, SetupFailureReason, SetupStep, failure_line, state_line,
    },
    sheet::{SheetEvent, SheetView},
    sign_in::{SignInEvent, SignInScreen, SignInView},
    store::{FirstRunStep, NOT_CONNECTED, Phase, Store, StoreEvent},
    today::{Today, TodayEvent},
    tour::{Tour, TourCard, TourEvent, first_run_cards},
    update::{self, UpdateEvent, UpdatePhase, UpdateState, UpdateStatus},
    upgrade::{UpgradeEvent, UpgradeView},
    voice::{Voice, VoiceEvent},
    voice_pill::SETTINGS_LABEL,
};

const DEFAULT_WINDOW_WIDTH: f32 = 1440.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 900.0;
const MIN_WINDOW_WIDTH: f32 = 640.0;
const MIN_WINDOW_HEIGHT: f32 = 420.0;
const WINDOW_CASCADE_STEP: f32 = 28.0;

#[derive(Default)]
struct WindowCounter {
    next: usize,
}

impl Global for WindowCounter {}

impl WindowCounter {
    fn next_number(cx: &mut App) -> usize {
        if !cx.has_global::<Self>() {
            cx.set_global(Self { next: 0 });
        }
        let counter = cx.global_mut::<Self>();
        counter.next += 1;
        counter.next
    }
}

/// A sheet the window has open.
struct OpenSheet {
    at: SheetRef,
    view: Entity<SheetView>,
    /// Whether the record was opened from a row of a list, so in a wide window it shows
    /// in a pane beside that list.
    from_list: bool,
    /// The read that is under way. Dropping it stops waiting for its answer.
    load: Option<Task<()>>,
    _events: Subscription,
}

mod sidebar;
mod whatsapp;

/// Settings the window has open.
struct ShownSettings {
    view: Entity<SettingsView>,
    _events: Subscription,
}

/// The mailbox the window has open.
struct ShownMail {
    view: Entity<MailView>,
    connect: Entity<MailConnectView>,
    /// Whether the person asked to connect a refused mailbox again.
    connecting_again: bool,
    _events: Subscription,
}

/// The upgrade page the window has open over Settings.
struct ShownUpgrade {
    view: Entity<UpgradeView>,
    state: UpgradeState,
    _events: Subscription,
}

/// The moving screen the window has open over everything else.
struct ShownMoving {
    view: Entity<MovingView>,
    state: MovingState,
    _events: Subscription,
}

/// A file the window has open in its editor view.
struct ShownFile {
    view: Entity<FileView>,
    _events: Subscription,
}

/// An ask typed in the bar that waits for the open file to save before it is sent.
struct PendingAsk {
    /// The words the person asked.
    words: String,
    /// The number that tells this waiting ask from a later one.
    wait: u64,
    /// Whether the open file waits for its changes to reach a Cloud machine.
    cloud: bool,
}

/// What a toast this window showed said, as the live pictures read it. It has no `Debug`,
/// so that what a workspace or a person said is never printed by accident.
pub struct ShownTell {
    /// The toast's words.
    pub words: String,
    /// Its tone.
    pub tone: ToastTone,
    /// The word on its action, when it has one.
    pub action: Option<String>,
    /// The hand change its action takes back, when it takes one back.
    pub undo: Option<i64>,
}

/// What kind of turn completed and waited for the store to finish reading.
enum CompletionKind {
    /// A turn during the first run's Build step, which only notifies the computer.
    Build,
    /// A change asked for from the Ready screen, which lights the rows it brought.
    ReadyChange,
    /// An ordinary turn of the workspace.
    Turn,
}

/// A completed turn whose prepared rows wait for the store to finish reading.
struct PendingCompletion {
    /// The ids of the rows on Today that asked when the request was sent.
    before: Vec<i64>,
    /// The reply's words.
    summary: String,
    /// The kind of turn that completed.
    kind: CompletionKind,
}

/// What a copy being opened on this computer was asked for from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOrigin {
    /// `Open it on this computer` on the ended page of a business on Cloud.
    EndedOpen,
    /// The `Your data` part of Settings.
    SettingsOpen,
    /// A copy file that came from outside Blank.
    Outside,
}

/// A copy action that waits for the open file to save before it goes on.
struct PendingCopy {
    /// What to do once the file is saved.
    action: CopyPending,
    /// The number that tells this waiting action from a later one.
    wait: u64,
}

/// What goes on once the open file is saved before a copy opens.
enum CopyPending {
    /// Ask whether the workspace holds anything and open or ask about `path`.
    CheckHolds { path: PathBuf, origin: CopyOrigin },
    /// Open a copy downloaded from the ended page of a business on Cloud.
    OpenEnded { path: PathBuf },
}

/// Root view for each `blank` application window.
pub struct BlankWindow {
    workspace: Workspace,
    place: Place,
    focus_handle: FocusHandle,
    bar: Entity<Bar>,
    _bar_subscription: Subscription,
    voice: Entity<Voice>,
    _voice_events: Subscription,
    today: Entity<Today>,
    _today_subscription: Subscription,
    _today_decisions: Subscription,
    scheduled: Entity<ScheduledView>,
    /// The first-run screen shown in place of Today and the lists while a workspace is on its
    /// first run.
    first_run: Entity<FirstRunView>,
    /// The first-run step the picture tool put a window without a store on.
    first_run_preview: Option<FirstRunStep>,
    /// The first-run step shown last, so that falling back to Describe forgets held asks.
    shown_step: Option<FirstRunStep>,
    /// The throwaway preview the Ready screen shows in its pane.
    pub(crate) setup_preview: Entity<crate::setup_preview::SetupPreview>,
    /// Tells when the setup preview's pane changed, so the window draws it again.
    _setup_preview_observation: Subscription,
    /// The asks typed during the first run that wait to be sent, oldest first.
    held: VecDeque<(String, bool)>,
    /// The words of the request this window sent last, for the first-run build screen.
    request_words: Option<String>,
    /// The answer to the last change asked for from the Ready screen.
    ready_answer: Option<ReadyAnswer>,
    /// Whether a change was made from the Ready screen, so its field asks for anything
    /// else.
    ready_said: bool,
    /// The rows of the Ready screen that the last change brought anew.
    ready_lit: Vec<usize>,
    /// The Ready screen's rows before the change under way, to tell what it brought anew.
    ready_old_lines: Option<Vec<String>>,
    _first_run_events: Subscription,
    list: Entity<ListView>,
    list_load: Option<Task<()>>,
    _list_events: Subscription,
    page: Entity<PageView>,
    _page_events: Subscription,
    /// The read of the open page that is under way. Dropping it stops waiting for its
    /// answer.
    page_load: Option<Task<()>>,
    /// The page the read under way is for.
    page_reading: Option<String>,
    /// Whether a notice came while the page was being read, so it is read once more after.
    page_reread: bool,
    /// The process chosen in each list, by the list's id. A list that is not here shows
    /// all its rows.
    chosen_scopes: HashMap<String, String>,
    /// What a person chose in each list: its sort, search, filters and saved view.
    chosen_finds: FindBook,
    /// How many rows match the page the list view shows, for the header's aside.
    list_matching: MatchingCell,
    /// Tells when a tile on the open list opens something, or when what a person chose
    /// in the list changes.
    list_notices: Option<Subscription>,
    /// The open sheets. The last one is on top.
    sheets: Vec<OpenSheet>,
    /// Settings, while open over what the window shows or fading away.
    settings: Leave<ShownSettings>,
    /// The mailbox, while open as a view of its own or fading away.
    mail: Leave<ShownMail>,
    /// WhatsApp, open or not.
    whatsapp: whatsapp::WindowWhatsApp,
    sidebar: sidebar::WindowSidebar,
    /// The writing window that floats at the bottom right over every view.
    mail_write: Entity<MailWriteView>,
    _mail_write_events: Subscription,
    /// The mailbox a window without a store shows, for pictures.
    mail_preview: Option<Mailbox>,
    /// The upgrade page, while open over Settings or fading away.
    upgrade: Leave<ShownUpgrade>,
    /// The moving screen, when it is open over everything else.
    moving: Option<ShownMoving>,
    /// The prices for Cloud, once the service has given them.
    prices: Option<Prices>,
    /// The number of seats last chosen in the upgrade page, kept while the window is open.
    upgrade_seats: Option<u32>,
    /// The number of seats this person registered interest in, kept while the window is open.
    interest: Option<u32>,
    /// The file shown in the editor view, when one is.
    file: Option<ShownFile>,
    /// A file handed to the window on the sign-in screen, shown once the person is signed in.
    waiting_file: Option<PathBuf>,
    /// The kind of new file asked for on the sign-in screen, opened once the person is signed in.
    pub(crate) waiting_new_file: Option<blank_editor_wire::FileKind>,
    /// An ask waiting for the open file to save before it is sent.
    pending_ask: Option<PendingAsk>,
    /// The next number for an ask waiting for a save.
    next_ask_wait: u64,
    /// Whether the running request uses a file tool.
    file_work_active: bool,
    /// The file view the running request locked, when one was shown.
    file_work: Option<WeakEntity<FileView>>,
    /// The sign-in screen shown in place of the whole window while nobody is signed in.
    sign_in: Entity<SignInView>,
    /// The sign-in screen the picture tool put a window without a store on.
    sign_in_preview: Option<SignInScreen>,
    _sign_in_events: Subscription,
    /// How the AI stands when the window has no store. The picture tool gives a window
    /// this standing so that its pictures can show the AI's states.
    standing: Option<AiStanding>,
    /// How setting the AI up stands when the window has no store. The picture tool gives a
    /// window this set-up so that its pictures can show it.
    setup: AiSetup,
    /// Whether the person may ask the AI when the window has no store. The picture tool
    /// gives a window this so that its pictures can show the window without the AI.
    ai_allowed_preview: bool,
    store: Option<Entity<Store>>,
    _store_subscription: Option<Subscription>,
    /// Tells how the request this window sent for the AI goes.
    _store_events: Option<Subscription>,
    /// The request the bar follows, by the id the store gave back.
    request: Option<String>,
    _activation: Option<Subscription>,
    /// The ids of the rows on Today that asked when the request this window follows was sent.
    asking_before: Vec<i64>,
    /// A turn that completed while the store was still reading, waiting to be counted.
    pending_completion: Option<PendingCompletion>,
    /// Tells when the store has finished reading, to count what a turn prepared.
    completion_watch: Option<Subscription>,
    /// The toast stack drawn above the bar on every view of the workspace.
    toasts: Entity<ToastHolder>,
    /// Where the top bar's tabs were last drawn, for the tour.
    top_bar_bounds: TopBarBounds,
    /// Where the bar was last drawn, in window coordinates, for the tour.
    bar_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The tour the window is showing, when one is.
    tour: Option<Entity<Tour>>,
    /// Whether this window's Approve was pressed and the first run has not ended yet.
    tour_approved: bool,
    /// Tells when the tour ended.
    _tour_events: Option<Subscription>,
    /// Tells when a toast's action was clicked.
    _toast_events: Subscription,
    /// What each shown toast's action does, by the toast's id.
    toast_actions: HashMap<u64, attention::ToastAction>,
    /// The last toasts this window showed, newest last, for the live pictures to read.
    shown_tells: Vec<ShownTell>,
    /// The next id to give a toast.
    next_toast: u64,
    /// The id of the last hand change told to this window.
    last_hand_change: Option<i64>,
    /// The updates state this window shows.
    updates: Option<Entity<UpdateState>>,
    /// Tells when the updates state changes, to refresh Settings and the bar.
    _updates_observation: Option<Subscription>,
    /// Tells when the updates state says a restart failed.
    _updates_events: Option<Subscription>,
    /// Whether this window asked for the restart now under way.
    restart_asked: bool,
    /// A restart waiting for the open file to save before it puts the new version in place.
    pending_restart: Option<u64>,
    /// The next number for a restart waiting for a save.
    next_restart_wait: u64,
    /// A copy chosen in Settings that waits for the person to say yes.
    waiting_copy: Option<PathBuf>,
    /// What the copy being opened here was asked for from.
    copy_origin: Option<CopyOrigin>,
    /// Why the last copy chosen in Settings could not be opened.
    settings_problem: Option<CopyProblem>,
    /// A temporary copy downloaded for opening, removed when opening ends.
    copy_temp: Option<PathBuf>,
    /// A download of a copy under way in this window.
    copy_download: Option<CopyDownload>,
    /// The next number to give a copy download.
    next_copy_download: u64,
    /// Opening a copy waits for the open file to save before it goes on.
    pending_copy: Option<PendingCopy>,
    /// The next number to give a copy waiting for a save.
    next_copy_wait: u64,
    /// Counts changes of the business the window shows, so state from an earlier one goes.
    world: u64,
    /// The page shown when the Cloud workspace ended, when one is shown.
    ended: Option<Entity<EndedView>>,
    /// Tells what the ended page's buttons say.
    _ended_events: Option<Subscription>,
    /// A notice the picture tool puts on the top bar without a store.
    cloud_notice_preview: Option<CloudNotice>,
    /// An opening screen the picture tool puts in place of Today without a store.
    cloud_opening_preview: Option<CloudOpening>,
    /// What Cloud holds for a paid window without a store. The picture tool uses this.
    cloud_plan_preview: Option<CloudPlan>,
    /// The move this window last answered the store about saving its open file for.
    pub(crate) move_checked: u64,
    /// How the main screen now showing enters, and whether it stays still.
    screen_side: Side,
    screen_distance: f32,
    screen_duration: Duration,
    screen_skip: bool,
    /// The width of the window when it was last drawn.
    viewport_width: f32,
    /// The room this window itself has on screen.
    room: Room,
    /// Whether this window lives inside another window's pane as a preview.
    preview: bool,
    /// The record shown beside a list, while it is open or fading away.
    pane_leave: Leave<Entity<SheetView>>,
    /// Whether the pane just opened, so its first record stands still.
    pane_opening: bool,
    /// Whether the pane that just closed is still fading over the list.
    pane_leaving: bool,
    /// Whether the window should take the keys back on the next drawing.
    refocus_window: bool,
    /// Whether the top bar's line and names should stand still on the next drawing.
    top_bar_snap: bool,
}

impl BlankWindow {
    pub fn new(
        workspace: Workspace,
        items: Vec<TodayItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let bar = cx.new(|cx| Bar::new(window, cx));
        let bar_subscription = cx.subscribe_in(&bar, window, |this, _, event, window, cx| {
            this.bar_event(event, window, cx);
        });
        let voice = cx.new(|cx| Voice::new(bar.clone(), window, cx));
        let voice_events = cx.subscribe_in(
            &voice,
            window,
            |this, _, event: &VoiceEvent, window, cx| match event {
                VoiceEvent::Send(text) => this.send_words(text, window, cx),
            },
        );
        let today = cx.new(|_| Today::new(items));
        let today_subscription = cx.observe(&today, |_, _, cx| cx.notify());
        let today_decisions = cx.subscribe(&today, |this, _, event: &TodayEvent, cx| {
            this.today_event(event, cx);
        });
        let list = cx.new(|_| ListView::new());
        let chosen_finds = list.read(cx).find_book();
        let list_matching: MatchingCell = list.read(cx).matching_count();
        let list_events = cx.subscribe_in(
            &list,
            window,
            |this, _, event: &ListEvent, window, cx| match event {
                ListEvent::Opened(at) => this.open_list_row(at.clone(), cx),
                ListEvent::WhatsApp(whom) => this.write_on_whatsapp(whom, cx),
                ListEvent::Told { words, tone, undo } => this.told(words.clone(), *tone, *undo, cx),
                ListEvent::Arranged {
                    list,
                    words,
                    before,
                } => this.show_toast(
                    words.clone(),
                    ToastTone::Good,
                    Some(attention::ToastAction::PutBack {
                        list: list.clone(),
                        look: before.clone(),
                    }),
                    cx,
                ),
                ListEvent::Asked { words } => this.asked_for_column(words.clone(), window, cx),
            },
        );
        let page = cx.new(|_| PageView::new());
        let page_events = cx.subscribe(&page, |this, _, event: &PageEvent, cx| match event {
            PageEvent::Opened(open) => this.open_page_target(open.clone(), cx),
            PageEvent::Moved {
                card,
                table,
                column,
                value,
                column_name,
            } => this.move_card(
                card,
                table.clone(),
                column.clone(),
                value.clone(),
                column_name.clone(),
                cx,
            ),
            PageEvent::Act { index, act } => this.run_page_action(*index, act.clone(), cx),
            PageEvent::WhatsApp(whom) => this.write_on_whatsapp(whom, cx),
            PageEvent::WriteEmail(draft) => this.compose_mail(draft.clone(), cx),
        });
        let first_run = cx.new(|_| FirstRunView::new());
        first_run.update(cx, |view, cx| view.set_bar(bar.clone(), cx));
        let first_run_events = cx.subscribe_in(
            &first_run,
            window,
            |this, _, event: &FirstRunEvent, window, cx| {
                this.first_run_event(event, window, cx);
            },
        );
        let sign_in = cx.new(|_| SignInView::new());
        let sign_in_events = cx.subscribe(&sign_in, |this, _, event: &SignInEvent, cx| {
            this.sign_in_event(event, cx);
        });
        let setup_preview = cx.new(crate::setup_preview::SetupPreview::new);
        let setup_preview_observation = cx.observe(&setup_preview, |_, _, cx| cx.notify());
        let toasts = cx.new(ToastHolder::new);
        let toast_events = cx.subscribe(&toasts, |this, _, event: &ToastEvent, cx| {
            this.toast_event(event, cx);
        });
        let mail_write = cx.new(MailWriteView::new);
        let mail_write_events = cx.subscribe(&mail_write, |this, _, event: &MailWriteEvent, cx| {
            this.mail_write_event(event, cx)
        });
        Self {
            workspace,
            place: Place::Today,
            focus_handle: cx.focus_handle(),
            bar,
            _bar_subscription: bar_subscription,
            voice,
            _voice_events: voice_events,
            today,
            _today_subscription: today_subscription,
            _today_decisions: today_decisions,
            scheduled: cx.new(ScheduledView::new),
            first_run,
            first_run_preview: None,
            shown_step: None,
            setup_preview,
            _setup_preview_observation: setup_preview_observation,
            held: VecDeque::new(),
            request_words: None,
            ready_answer: None,
            ready_said: false,
            ready_lit: Vec::new(),
            ready_old_lines: None,
            _first_run_events: first_run_events,
            list,
            list_load: None,
            _list_events: list_events,
            page,
            _page_events: page_events,
            page_load: None,
            page_reading: None,
            page_reread: false,
            chosen_scopes: HashMap::new(),
            chosen_finds,
            list_matching,
            list_notices: None,
            sheets: Vec::new(),
            settings: Leave::new().appearing(Side::Below, 8.0, OPEN),
            mail: Leave::new().appearing(Side::Below, 8.0, OPEN),
            whatsapp: whatsapp::WindowWhatsApp::new(cx),
            sidebar: sidebar::WindowSidebar::new(false, cx),
            mail_write,
            _mail_write_events: mail_write_events,
            mail_preview: None,
            upgrade: Leave::new().appearing(Side::Below, 8.0, OPEN),
            moving: None,
            prices: None,
            upgrade_seats: None,
            interest: None,
            file: None,
            waiting_file: None,
            waiting_new_file: None,
            pending_ask: None,
            next_ask_wait: 0,
            file_work_active: false,
            file_work: None,
            sign_in,
            sign_in_preview: None,
            _sign_in_events: sign_in_events,
            standing: None,
            setup: AiSetup::default(),
            ai_allowed_preview: true,
            store: None,
            _store_subscription: None,
            _store_events: None,
            request: None,
            _activation: None,
            asking_before: Vec::new(),
            pending_completion: None,
            completion_watch: None,
            toasts,
            _toast_events: toast_events,
            toast_actions: HashMap::new(),
            shown_tells: Vec::new(),
            next_toast: 0,
            top_bar_bounds: TopBarBounds::new(),
            bar_bounds: Rc::new(RefCell::new(None)),
            tour: None,
            tour_approved: false,
            _tour_events: None,
            last_hand_change: None,
            updates: None,
            _updates_observation: None,
            _updates_events: None,
            restart_asked: false,
            pending_restart: None,
            next_restart_wait: 0,
            waiting_copy: None,
            copy_origin: None,
            settings_problem: None,
            copy_temp: None,
            copy_download: None,
            next_copy_download: 0,
            pending_copy: None,
            next_copy_wait: 0,
            world: 0,
            ended: None,
            _ended_events: None,
            cloud_notice_preview: None,
            cloud_opening_preview: None,
            cloud_plan_preview: None,
            move_checked: 0,
            screen_side: Side::None,
            screen_distance: 0.0,
            screen_duration: QUICK,
            screen_skip: true,
            viewport_width: DEFAULT_WINDOW_WIDTH,
            room: Room::new(),
            preview: false,
            pane_leave: Leave::new().distance(16.0).appear(24.0, OPEN),
            pane_opening: false,
            pane_leaving: false,
            refocus_window: false,
            top_bar_snap: true,
        }
    }

    /// Takes what the store last read.
    fn copy_from(&mut self, store: &Entity<Store>, cx: &mut Context<Self>) {
        let (lists, pages, items, day) = {
            let store = store.read(cx);
            (
                store.lists().to_vec(),
                store.page_summaries().to_vec(),
                store.today().to_vec(),
                store.day().map(str::to_string),
            )
        };
        self.workspace.lists = lists;
        self.workspace.pages = pages;
        self.workspace.day = day;
        self.today
            .update(cx, |today, cx| today.set_items(items, cx));
    }

    /// Tells the window the Cloud prices the store knows, or takes them away when the
    /// business is no longer on this computer.
    fn sync_prices(&mut self, store: &Entity<Store>, cx: &mut Context<Self>) {
        let prices = store.read(cx).prices();
        match prices {
            Some(prices) if self.prices != Some(prices) => self.set_prices(prices, cx),
            None if self.prices.is_some() => {
                self.prices = None;
                if self.upgrade.is_open() {
                    self.upgrade.close(cx);
                }
                self.refresh_settings(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Closes what covers the workspace: Settings, the mailbox, WhatsApp and the upgrade
    /// page.
    fn close_covers(&mut self, cx: &mut Context<Self>) {
        self.leave_whatsapp(cx);
        if self.settings.is_open() {
            self.settings.close(cx);
        }
        if self.mail.is_open() {
            self.mail.close(cx);
        }
        if self.upgrade.is_open() {
            self.upgrade.close(cx);
        }
    }

    /// Forgets what the window showed of the business it left and shows Today again.
    fn reset_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.screen_still();
        self.top_bar_snap = true;
        self.place = Place::Today;
        self.workspace = Workspace::default();
        self.sheets.clear();
        if self.copy_origin.is_none() && self.settings.is_open() {
            self.settings.close(cx);
        }
        self.leave_whatsapp(cx);
        self.whatsapp.set_store(self.store.clone(), cx);
        if self.mail.is_open() {
            self.mail.close(cx);
        }
        if self.upgrade.is_open() {
            self.upgrade.close(cx);
        }
        self.file = None;
        self.file_work = None;
        self.file_work_active = false;
        self.pending_ask = None;
        self.pending_completion = None;
        self.completion_watch = None;
        self.request = None;
        self.request_words = None;
        self.ready_answer = None;
        self.ready_said = false;
        self.ready_lit.clear();
        self.ready_old_lines = None;
        self.asking_before.clear();
        self.list_load = None;
        self.page_load = None;
        self.page_reading = None;
        self.page_reread = false;
        self.chosen_scopes.clear();
        self.chosen_finds.borrow_mut().clear();
        self.list_matching.set(None);
        self.list.update(cx, |list, cx| list.clear(cx));
        self.page.update(cx, |page, cx| page.clear(cx));
        self.today
            .update(cx, |today, cx| today.set_items(Vec::new(), cx));
        self.held.clear();
        self.tour = None;
        self._tour_events = None;
        self.tour_approved = false;
        self.first_run_preview = None;
        self.shown_step = None;
        self.voice.update(cx, |voice, cx| voice.cancel(cx));
        if self.bar.read(cx).is_working() {
            self.bar.update(cx, |bar, cx| bar.restore(window, cx));
        }
        if self.bar.read(cx).is_done() {
            self.bar.update(cx, |bar, cx| bar.dismiss(window, cx));
        }
        self.bar.update(cx, |bar, cx| bar.set_text("", cx));
        self.toasts = cx.new(ToastHolder::new);
        self._toast_events = cx.subscribe(&self.toasts, |this, _, event: &ToastEvent, cx| {
            this.toast_event(event, cx);
        });
        self.toast_actions.clear();
        self.shown_tells.clear();
        self.last_hand_change = None;
        self.refresh_sign_in(cx);
    }

    /// Shows the ended page when the Cloud workspace ended, and keeps its update words
    /// current.
    fn refresh_ended(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        let reason = self.store.as_ref().and_then(|store| store.read(cx).ended());
        let Some(reason) = reason else {
            if self.ended.take().is_some() {
                self._ended_events = None;
                cx.notify();
            }
            return;
        };
        let update = self.update_status(cx);
        if let Some(view) = &self.ended {
            view.update(cx, |view, cx| {
                view.show(reason, cx);
                view.set_update(update, cx);
            });
        } else {
            let view = cx.new(|cx| EndedView::new(reason, cx));
            view.update(cx, |view, cx| view.set_update(update, cx));
            let events = cx.subscribe(&view, |this, _, event: &EndedEvent, cx| {
                this.ended_event(event, cx);
            });
            self.ended = Some(view);
            self._ended_events = Some(events);
            cx.notify();
        }
    }

    /// Starts opening a copy file that was chosen in Settings or came from outside.
    fn request_copy_chosen(&mut self, path: PathBuf, origin: CopyOrigin, cx: &mut Context<Self>) {
        if self.pending_copy.is_some() || self.copy_origin.is_some() {
            return;
        }
        self.settings_problem = None;
        self.request_copy_action(CopyPending::CheckHolds { path, origin }, cx);
    }

    /// Stops the AI's request, saves the open file when it has changes, and goes on with
    /// `action`.
    fn request_copy_action(&mut self, action: CopyPending, cx: &mut Context<Self>) {
        self.stop_request(cx);
        if let Some(store) = self.store.clone() {
            store.update(cx, |store, cx| store.stop_all(cx));
        }
        let saving = self.file.as_ref().and_then(|open| {
            let view = open.view.read(cx);
            (view.is_open() && view.needs_save()).then(|| open.view.clone())
        });
        if let Some(view) = saving {
            let wait = self.next_copy_wait;
            self.next_copy_wait = self.next_copy_wait.wrapping_add(1);
            self.pending_copy = Some(PendingCopy { action, wait });
            view.update(cx, |view, cx| view.save_now(cx));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                this.update(cx, |this, cx| this.copy_save_timeout(wait, cx))
                    .ok();
            })
            .detach();
        } else {
            self.continue_copy_action(action, cx);
        }
    }

    /// Goes on with a copy action when the open file took too long to say it saved.
    fn copy_save_timeout(&mut self, wait: u64, cx: &mut Context<Self>) {
        if self
            .pending_copy
            .as_ref()
            .is_some_and(|pending| pending.wait == wait)
            && let Some(pending) = self.pending_copy.take()
        {
            self.continue_copy_action(pending.action, cx);
        }
    }

    /// Gives up a copy action because the open file could not be saved.
    fn copy_action_unsaved(&mut self, cx: &mut Context<Self>) {
        self.waiting_copy = None;
        self.copy_origin = None;
        self.settings_problem = None;
        if let Some(temp) = self.copy_temp.take() {
            let _ = std::fs::remove_file(temp);
        }
        if let Some(view) = &self.ended {
            view.update(cx, |view, cx| view.set_copy(CopyDisplay::Idle, cx));
        }
        self.refresh_settings(cx);
        self.show_toast("Blank could not save this file.", ToastTone::Bad, None, cx);
    }

    /// Goes on with a copy action once the open file is saved.
    fn continue_copy_action(&mut self, action: CopyPending, cx: &mut Context<Self>) {
        match action {
            CopyPending::CheckHolds { path, origin } => self.check_copy_holds(path, origin, cx),
            CopyPending::OpenEnded { path } => {
                self.begin_open_copy(path, CopyOrigin::EndedOpen, cx)
            }
        }
    }

    /// Asks whether the workspace holds anything, then opens `path` or asks about it.
    fn check_copy_holds(&mut self, path: PathBuf, origin: CopyOrigin, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            self.copy_holds_checked(path, origin, true, cx);
            return;
        };
        if let Some(asked) = store.read(cx).holds(cx) {
            cx.spawn(async move |this, cx| {
                let holds = asked.await.unwrap_or(true);
                this.update(cx, |this, cx| {
                    this.copy_holds_checked(path, origin, holds, cx)
                })
                .ok();
            })
            .detach();
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let next = this.update(cx, |this, cx| {
                    let Some(store) = this.store.clone() else {
                        return Some(None);
                    };
                    let store = store.read(cx);
                    if let Some(asked) = store.holds(cx) {
                        return Some(Some(asked));
                    }
                    (!matches!(store.phase(), Phase::Opening | Phase::Restarting)).then_some(None)
                });
                match next {
                    Ok(Some(Some(asked))) => {
                        let holds = asked.await.unwrap_or(true);
                        this.update(cx, |this, cx| {
                            this.copy_holds_checked(path, origin, holds, cx)
                        })
                        .ok();
                        return;
                    }
                    Ok(Some(None)) => {
                        this.update(cx, |this, cx| {
                            this.copy_holds_checked(path, origin, true, cx)
                        })
                        .ok();
                        return;
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        })
        .detach();
    }

    /// Shows the question about `path` when the workspace holds something, or opens it.
    fn copy_holds_checked(
        &mut self,
        path: PathBuf,
        origin: CopyOrigin,
        holds: bool,
        cx: &mut Context<Self>,
    ) {
        if holds {
            self.waiting_copy = Some(path);
            self.copy_origin = Some(origin);
            self.settings_problem = None;
            if !self.settings.is_open() {
                self.open_settings_on(Some(SettingsPart::Data), cx);
            }
            self.refresh_settings(cx);
            cx.notify();
        } else {
            self.begin_open_copy(path, origin, cx);
        }
    }

    /// Starts opening `path` in place of the workspace and shows that it is opening.
    fn begin_open_copy(&mut self, path: PathBuf, origin: CopyOrigin, cx: &mut Context<Self>) {
        self.waiting_copy = None;
        self.settings_problem = None;
        self.copy_origin = Some(origin);
        if origin == CopyOrigin::EndedOpen {
            if let Some(view) = &self.ended {
                view.update(cx, |view, cx| view.set_copy(CopyDisplay::Opening, cx));
            }
        } else {
            if !self.settings.is_open() {
                self.open_settings_on(Some(SettingsPart::Data), cx);
            }
            self.refresh_settings(cx);
        }
        if let Some(store) = self.store.clone() {
            store.update(cx, |store, cx| store.open_copy(path, cx));
        }
        cx.notify();
    }

    /// Starts fetching the newest copy on the ended page, to open it or save it.
    fn start_ended_download(&mut self, purpose: DownloadPurpose, cx: &mut Context<Self>) {
        if self.copy_download.is_some() || self.copy_origin.is_some() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let (cloud, kept, service, folder) = {
            let store = store.read(cx);
            let config = store.sign_in_service();
            (
                store.cloud_service(),
                store.kept_account(),
                blank_client::Service::new(config.issuer, config.client),
                store.workspace_folder().map(Path::to_path_buf),
            )
        };
        let Some(kept) = kept else {
            self.ended_download_problem(CopyProblem::NoCopy, cx);
            return;
        };
        let target = match purpose {
            DownloadPurpose::OpenOnComputer => {
                CopyTarget::Temporary(restore::temp_copy_path(folder.as_deref()))
            }
            DownloadPurpose::SaveToDownloads => match crate::cloud_file::downloads_folder() {
                Some(folder) => CopyTarget::Downloads(folder),
                None => {
                    self.ended_download_problem(CopyProblem::DownloadStopped, cx);
                    return;
                }
            },
        };
        let id = self.next_copy_download;
        self.next_copy_download = self.next_copy_download.wrapping_add(1);
        let job = CopyDownload::new(id, purpose);
        let report = job.reporter();
        let stop = job.stopper();
        self.copy_download = Some(job);
        if let Some(view) = &self.ended {
            view.update(cx, |view, cx| {
                view.set_copy(CopyDisplay::Loading { done: 0, total: 0 }, cx);
            });
        }
        let fetched = cx.background_spawn(async move {
            blank_client::block_on(async move {
                restore::fetch_newest_copy(cloud, kept, service, target, stop, report).await
            })
        });
        cx.spawn(async move |this, cx| {
            let result = fetched.await;
            this.update(cx, |this, cx| {
                this.copy_download_finished(id, purpose, result, cx)
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let active = this
                    .update(cx, |this, cx| {
                        let Some(job) = this.copy_download.as_ref().filter(|job| job.id == id)
                        else {
                            return false;
                        };
                        let (done, total) = job.progress();
                        if let Some(view) = &this.ended {
                            view.update(cx, |view, cx| {
                                view.set_copy(CopyDisplay::Loading { done, total }, cx);
                            });
                        }
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach();
    }

    /// Shows a problem before a download of a copy could start.
    fn ended_download_problem(&mut self, problem: CopyProblem, cx: &mut Context<Self>) {
        if let Some(view) = &self.ended {
            view.update(cx, |view, cx| {
                view.set_copy(CopyDisplay::Problem(problem), cx);
            });
        }
        cx.notify();
    }

    /// Takes a download of a copy that ended, starting the opening when it was for that.
    fn copy_download_finished(
        &mut self,
        id: u64,
        purpose: DownloadPurpose,
        result: Result<restore::SavedCopy, CopyProblem>,
        cx: &mut Context<Self>,
    ) {
        if self.copy_download.as_ref().is_none_or(|job| job.id != id) {
            return;
        }
        self.copy_download = None;
        match result {
            Ok(saved) => match purpose {
                DownloadPurpose::SaveToDownloads => {
                    if let Some(view) = &self.ended {
                        view.update(cx, |view, cx| view.set_copy(CopyDisplay::Saved, cx));
                    }
                    cx.notify();
                }
                DownloadPurpose::OpenOnComputer => {
                    self.copy_temp = Some(saved.path.clone());
                    if let Some(view) = &self.ended {
                        view.update(cx, |view, cx| view.set_copy(CopyDisplay::Opening, cx));
                    }
                    self.request_copy_action(CopyPending::OpenEnded { path: saved.path }, cx);
                }
            },
            Err(problem) => self.ended_download_problem(problem, cx),
        }
    }

    /// Takes the end of opening a copy: shows the toast or the problem in the place it
    /// came from, and removes the temporary copy when there was one.
    fn copy_opened(&mut self, result: Result<(), CopyProblem>, cx: &mut Context<Self>) {
        let Some(origin) = self.copy_origin.take() else {
            return;
        };
        if let Some(temp) = self.copy_temp.take() {
            let _ = std::fs::remove_file(temp);
        }
        match result {
            Ok(()) => match origin {
                CopyOrigin::EndedOpen => self.show_toast(
                    "Your business is back on this computer.",
                    ToastTone::Good,
                    None,
                    cx,
                ),
                CopyOrigin::SettingsOpen | CopyOrigin::Outside => {
                    self.settings_problem = None;
                    self.waiting_copy = None;
                    self.close_settings(cx);
                    self.show_toast("The copy is open.", ToastTone::Good, None, cx);
                }
            },
            Err(problem) => match origin {
                CopyOrigin::EndedOpen => {
                    if let Some(view) = &self.ended {
                        view.update(cx, |view, cx| {
                            view.set_copy(CopyDisplay::Problem(problem), cx);
                        });
                    }
                }
                CopyOrigin::SettingsOpen | CopyOrigin::Outside => {
                    self.settings_problem = Some(problem);
                    if !self.settings.is_open() {
                        self.open_settings_on(Some(SettingsPart::Data), cx);
                    }
                    self.refresh_settings(cx);
                }
            },
        }
        cx.notify();
    }

    /// Takes what the ended page says was clicked.
    fn ended_event(&mut self, event: &EndedEvent, cx: &mut Context<Self>) {
        match event {
            EndedEvent::UseOnThisComputer => {
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.use_on_this_computer(cx));
                }
            }
            EndedEvent::SignInAnother => {
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.sign_out(cx));
                }
            }
            EndedEvent::CheckForUpdates => self.check_for_updates(cx),
            EndedEvent::Restart => self.restart_into_update(cx),
            EndedEvent::Extra => {}
            EndedEvent::OpenOnComputer => {
                self.start_ended_download(DownloadPurpose::OpenOnComputer, cx);
            }
            EndedEvent::DownloadCopy => {
                self.start_ended_download(DownloadPurpose::SaveToDownloads, cx);
            }
            EndedEvent::CancelCopy => {
                if let Some(job) = self.copy_download.take() {
                    job.cancel();
                }
                if let Some(view) = &self.ended {
                    view.update(cx, |view, cx| view.set_copy(CopyDisplay::Idle, cx));
                }
            }
        }
    }

    /// Whether this window opens its business on Cloud.
    pub fn is_on_cloud(&self, cx: &App) -> bool {
        self.store
            .as_ref()
            .is_some_and(|store| store.read(cx).is_on_cloud())
    }

    /// Puts `notice` on the top bar of a window without a store. The picture tool uses this.
    pub fn set_cloud_notice(&mut self, notice: CloudNotice, cx: &mut Context<Self>) {
        self.cloud_notice_preview = Some(notice);
        cx.notify();
    }

    /// Puts what Cloud holds on a paid window without a store. The picture tool uses this.
    pub fn set_cloud_plan(&mut self, plan: CloudPlan, cx: &mut Context<Self>) {
        self.cloud_plan_preview = Some(plan);
        cx.notify();
    }

    /// Puts `opening` in place of Today on a window without a store. The picture tool uses
    /// this.
    pub fn set_cloud_opening(&mut self, opening: CloudOpening, cx: &mut Context<Self>) {
        self.cloud_opening_preview = Some(opening);
        cx.notify();
    }

    /// Puts the ended page on a window without a store. The picture tool uses this.
    pub fn set_ended_preview(
        &mut self,
        reason: EndedReason,
        update: crate::update::UpdateStatus,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = &self.ended {
            view.update(cx, |view, cx| {
                view.show(reason, cx);
                view.set_update(update, cx);
            });
        } else {
            let view = cx.new(|cx| EndedView::new(reason, cx));
            view.update(cx, |view, cx| view.set_update(update, cx));
            let events = cx.subscribe(&view, |this, _, event: &EndedEvent, cx| {
                this.ended_event(event, cx);
            });
            self.ended = Some(view);
            self._ended_events = Some(events);
        }
        cx.notify();
    }

    /// What the top bar and Settings say about a plan this account pays for.
    fn cloud_plan(&self, cx: &App) -> Option<CloudPlan> {
        if let Some(plan) = self.cloud_plan_preview {
            return Some(plan);
        }
        self.store
            .as_ref()
            .and_then(|store| store.read(cx).cloud_plan())
    }

    /// Puts the ended page's copy state on a window without a store. The picture tool uses
    /// this.
    pub fn set_ended_copy_preview(&mut self, copy: CopyDisplay, cx: &mut Context<Self>) {
        if let Some(view) = &self.ended {
            view.update(cx, |view, cx| view.set_copy(copy, cx));
            cx.notify();
        }
    }

    /// The ended page, when one is shown in this window.
    pub fn ended(&self) -> Option<&Entity<EndedView>> {
        self.ended.as_ref()
    }

    /// What the top bar says about the line to Cloud, when it says anything.
    fn cloud_notice(&self, cx: &App) -> Option<CloudNotice> {
        if let Some(notice) = self.cloud_notice_preview {
            return Some(notice);
        }
        self.store
            .as_ref()
            .and_then(|store| store.read(cx).cloud_notice())
    }

    /// What the window shows while its Cloud workspace was never open yet.
    fn cloud_opening(&self, cx: &App) -> Option<CloudOpening> {
        if let Some(opening) = self.cloud_opening_preview {
            return Some(opening);
        }
        self.store
            .as_ref()
            .and_then(|store| store.read(cx).cloud_opening())
    }

    /// The text shown in place of Today while a Cloud workspace was never open yet.
    fn cloud_opening_screen(&self, opening: CloudOpening, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let (title, line) = match opening {
            CloudOpening::Unreachable => (
                "Blank can't reach your server.",
                "Check your internet connection. Blank keeps trying.",
            ),
            CloudOpening::Starting => (
                "Your server is starting.",
                "This takes a few minutes the first time.",
            ),
        };
        let mut block = div()
            .flex()
            .flex_col()
            .items_start()
            .pt(px(20.0))
            .px(px(26.0))
            .pb(px(22.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .text_color(colors.soft)
                    .child(WorkingRing::new(WorkingRingSize::Small))
                    .child(
                        div()
                            .text_plan()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.ink)
                            .child(title),
                    ),
            )
            .child(
                div()
                    .mt(px(2.0))
                    .max_w(px(420.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(line),
            );
        if opening == CloudOpening::Unreachable {
            block = block.child(div().mt(px(14.0)).child(
                Button::new("cloud-opening-try-now", "Try now").on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(store) = &this.store {
                            store.update(cx, |store, _| store.try_line_now());
                        }
                    },
                )),
            ));
        }
        block
    }

    /// A window on the app's workspace.
    pub fn with_store(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::on_store(store, false, None, window, cx)
    }

    /// A window that lives inside another window's pane on `store`, showing `place` or
    /// Today when it is `None`.
    pub fn for_preview(
        store: Entity<Store>,
        place: Option<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::on_store(store, true, place, window, cx);
        // The store is open already, so nothing else would read what the first tab shows.
        this.load_list(cx);
        this.load_page(cx);
        this
    }

    /// Where this window opens, when a preview was told.
    pub fn place(&self) -> Place {
        self.place.clone()
    }

    /// A window on `store` that is a preview when `preview` is true, opening at `place`.
    fn on_store(
        store: Entity<Store>,
        preview: bool,
        place: Option<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(Workspace::default(), Vec::new(), window, cx);
        if preview {
            this.preview = true;
            this.sidebar = sidebar::WindowSidebar::new(true, cx);
        }
        if let Some(place) = place {
            this.place = place;
        }
        this.world = store.read(cx).world();
        this.copy_from(&store, cx);
        this.sync_prices(&store, cx);
        this._store_subscription =
            Some(cx.observe_in(&store, window, |this, store, window, cx| {
                let world = store.read(cx).world();
                if this.world != world {
                    this.world = world;
                    this.reset_workspace(window, cx);
                }
                this.copy_from(&store, cx);
                this.sync_prices(&store, cx);
                this.refresh_settings(cx);
                this.refresh_mail(cx);
                this.load_list(cx);
                this.load_sheet(cx);
                this.load_page(cx);
                this.refresh_sign_in(cx);
                this.refresh_first_run(window, cx);
                this.refresh_ended(cx);
                crate::moving_up::sync_window(this, &store, window, cx);
                cx.notify();
            }));
        this.store = Some(store.clone());
        this.mail_write
            .update(cx, |view, cx| view.set_store(store.clone(), cx));
        this.whatsapp.set_store(Some(store.clone()), cx);
        this.refresh_sign_in(cx);
        this.refresh_first_run(window, cx);
        this.refresh_ended(cx);
        this._store_events =
            Some(
                cx.subscribe_in(&store, window, |this, _, event: &StoreEvent, window, cx| {
                    this.store_event(event, window, cx);
                }),
            );
        this._activation = Some(cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                cx.dismiss_system_notification(attention::NOTIFICATION_TAG)
                    .detach();
                if let Some(store) = this.store.clone() {
                    let settings_open = this.settings.is_open();
                    store.update(cx, |store, cx| {
                        store.came_to_front(cx);
                        if settings_open {
                            store.cloud_refresh(cx);
                        }
                        let look_again = store
                            .ai()
                            .is_some_and(|standing| standing.state != AiState::Ready);
                        store.read(cx);
                        if look_again {
                            store.look_again(cx);
                        }
                    });
                }
            }
        }));
        if let Some(updates) = UpdateState::shared(cx) {
            this.attach_updates(updates, cx);
        }
        this
    }

    /// Attaches `updates` to this window so its bar and Settings follow the app's updates.
    fn attach_updates(&mut self, updates: Entity<UpdateState>, cx: &mut Context<Self>) {
        let observation = cx.observe(&updates, |this, _, cx| {
            this.refresh_settings(cx);
            this.refresh_ended(cx);
            cx.notify();
        });
        let events = cx.subscribe(&updates, |this, _, event: &UpdateEvent, cx| {
            if matches!(event, UpdateEvent::RestartFailed) && this.restart_asked {
                this.restart_asked = false;
                this.pending_restart = None;
                this.show_toast(update::RESTART_FAILED, ToastTone::Bad, None, cx);
            }
        });
        self.updates = Some(updates);
        self._updates_observation = Some(observation);
        self._updates_events = Some(events);
    }

    /// Gives a window without the app's updates state `updates` to show. The picture tool
    /// uses this.
    pub fn set_updates(&mut self, updates: Entity<UpdateState>, cx: &mut Context<Self>) {
        self.attach_updates(updates, cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    /// What windows show about updates now.
    fn update_status(&self, cx: &App) -> UpdateStatus {
        self.updates
            .as_ref()
            .map(|updates| updates.read(cx).status())
            .unwrap_or_default()
    }

    pub fn today(&self) -> &Entity<Today> {
        &self.today
    }

    pub fn list(&self) -> &Entity<ListView> {
        &self.list
    }

    pub fn page(&self) -> &Entity<PageView> {
        &self.page
    }

    /// The bar at the bottom of the window.
    pub fn bar(&self) -> &Entity<Bar> {
        &self.bar
    }

    /// Shows a toast above the bar with its words, its tone and, when given, the action the
    /// window carries out when it is clicked.
    pub fn show_toast(
        &mut self,
        words: impl Into<String>,
        tone: ToastTone,
        action: Option<attention::ToastAction>,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_toast;
        self.next_toast = self.next_toast.wrapping_add(1);
        let words = words.into();
        let action_word = match &action {
            Some(attention::ToastAction::Undo(_))
            | Some(attention::ToastAction::PutBack { .. }) => Some(attention::UNDO.to_string()),
            Some(attention::ToastAction::Show(_)) => Some(attention::SHOW.to_string()),
            Some(attention::ToastAction::MicrophoneSettings) => Some(SETTINGS_LABEL.to_string()),
            None => None,
        };
        let undo = match &action {
            Some(attention::ToastAction::Undo(change)) => Some(*change),
            _ => None,
        };
        self.shown_tells.push(ShownTell {
            words: words.clone(),
            tone,
            action: action_word,
            undo,
        });
        if self.shown_tells.len() > 3 {
            self.shown_tells.remove(0);
        }
        let mut toast = Toast::new(id, words).tone(tone);
        match &action {
            Some(attention::ToastAction::Undo(_))
            | Some(attention::ToastAction::PutBack { .. }) => toast = toast.action(attention::UNDO),
            Some(attention::ToastAction::Show(_)) => toast = toast.action(attention::SHOW),
            Some(attention::ToastAction::MicrophoneSettings) => {
                toast = toast.action(SETTINGS_LABEL);
            }
            None => {}
        }
        if let Some(action) = action {
            self.toast_actions.insert(id, action);
        }
        self.toasts.update(cx, |holder, cx| holder.push(toast, cx));
    }

    /// Takes what a toast tells the window: its action was clicked.
    fn toast_event(&mut self, event: &ToastEvent, cx: &mut Context<Self>) {
        match event {
            ToastEvent::Action(id) => {
                let Some(action) = self.toast_actions.remove(id) else {
                    return;
                };
                match action {
                    attention::ToastAction::Undo(change) => self.undo_change(change, cx),
                    attention::ToastAction::Show(row) => self.reveal_today_row(row, cx),
                    attention::ToastAction::PutBack { list, look } => {
                        self.put_back_look(&list, look, cx)
                    }
                    attention::ToastAction::MicrophoneSettings => blank_mic::open_privacy_page(),
                }
            }
        }
    }

    /// Puts one list's columns back as they were before an arrangement, through the list
    /// view so it reads the list again as any arrangement does.
    fn put_back_look(&mut self, list: &str, look: blank_core::ListLook, cx: &mut Context<Self>) {
        self.list
            .update(cx, |list_view, cx| list_view.arrange_again(list, look, cx));
    }

    /// Takes back the hand change with `change` and says in a toast how that went.
    fn undo_change(&mut self, change: i64, cx: &mut Context<Self>) {
        if self.last_hand_change == Some(change) {
            self.last_hand_change = None;
        }
        let asked = self
            .store
            .as_ref()
            .and_then(|store| store.update(cx, |store, cx| store.undo_change(change, cx)));
        match asked {
            Some(asked) => {
                cx.spawn(async move |this, cx| {
                    let result = asked.await;
                    this.update(cx, |this, cx| match result {
                        Ok(undone) if undone.done => {
                            this.forget_undo(change);
                            tracing::info!(change, "a hand change was taken back");
                            this.show_toast(attention::TAKEN_BACK, ToastTone::Good, None, cx);
                        }
                        Ok(undone) => {
                            tracing::info!(change, "a hand change was not taken back");
                            let words = undone
                                .refusal
                                .filter(|words| !words.trim().is_empty())
                                .unwrap_or_else(|| attention::UNDO_FAILED.to_string());
                            this.show_toast(words, ToastTone::Bad, None, cx);
                        }
                        Err(_) => {
                            tracing::warn!(change, "a hand change could not be taken back");
                            this.show_toast(attention::UNDO_FAILED, ToastTone::Bad, None, cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
            None => {
                tracing::warn!(change, "a hand change could not be taken back");
                self.show_toast(attention::UNDO_FAILED, ToastTone::Bad, None, cx);
            }
        }
    }

    /// Makes any toast whose action would take `change` back again do nothing.
    fn forget_undo(&mut self, change: i64) {
        self.toast_actions.retain(
            |_, action| !matches!(action, attention::ToastAction::Undo(id) if *id == change),
        );
    }

    /// Gives a window without a store the AI standing a store would hold.
    pub fn set_standing(&mut self, standing: AiStanding, cx: &mut Context<Self>) {
        self.standing = Some(standing);
        self.refresh_settings(cx);
        cx.notify();
    }

    /// Gives a window without a store the set-up a store would hold.
    pub fn set_setup(&mut self, setup: AiSetup, cx: &mut Context<Self>) {
        self.setup = setup;
        self.refresh_settings(cx);
        cx.notify();
    }

    /// Gives a window without a store whether the person may ask the AI. The picture tool
    /// uses this.
    pub fn set_ai_allowed(&mut self, allowed: bool, cx: &mut Context<Self>) {
        self.ai_allowed_preview = allowed;
        cx.notify();
    }

    /// Whether the person using this window may ask the AI.
    fn ai_allowed(&self, cx: &App) -> bool {
        match &self.store {
            Some(store) => store.read(cx).ai_allowed(),
            None => self.ai_allowed_preview,
        }
    }

    /// Puts a window without a store on `step` of a first run, showing `screen`. The picture
    /// tool uses this.
    pub fn set_first_run(
        &mut self,
        step: FirstRunStep,
        screen: FirstRunScreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.first_run_preview = Some(step);
        self.first_run.update(cx, |view, cx| view.show(screen, cx));
        let describe = step == FirstRunStep::Describe;
        self.bar.update(cx, |bar, cx| {
            bar.set_frameless(describe, cx);
            bar.set_placeholder(describe.then_some(DESCRIBE_HINT), cx);
        });
        if describe {
            self.focus_bar_field(window, cx);
        }
        cx.notify();
    }

    /// Gives the first-run view the time to count from, in seconds since 1970. The picture
    /// tool uses this to hold the clock still.
    pub fn set_first_run_clock(
        &mut self,
        clock: impl Fn() -> u64 + Send + Sync + 'static,
        cx: &mut Context<Self>,
    ) {
        self.first_run
            .update(cx, |view, cx| view.set_clock(clock, cx));
    }

    /// Shows the tour on `cards`, starting at `at`. The picture tool uses this.
    pub fn set_tour_preview(
        &mut self,
        cards: Vec<TourCard>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tour(cards, at, window, cx);
    }

    /// Shows `cards` as the window's tour, starting at `at`.
    fn open_tour(
        &mut self,
        cards: Vec<TourCard>,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            return;
        }
        let tabs = self.top_bar_bounds.clone();
        let bar_bounds = self.bar_bounds.clone();
        let bar = self.bar.clone();
        let tour = cx.new(|cx| Tour::new(cards, at, tabs, bar_bounds, bar, cx));
        let handle = tour.read(cx).focus_handle(cx);
        let events = cx.subscribe_in(&tour, window, |this, _, _: &TourEvent, window, cx| {
            if this.tour.is_some() {
                this.tour = None;
                this.focus_bar_field(window, cx);
                cx.notify();
            }
        });
        self._tour_events = Some(events);
        self.tour = Some(tour);
        window.defer(cx, move |window, cx| {
            window.focus(&handle, cx);
        });
        cx.notify();
    }

    /// Moves the keyboard to the bar's field once the frame settles.
    fn focus_bar_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        let bar = self.bar.clone();
        window.defer(cx, move |window, cx| {
            bar.update(cx, |bar, cx| bar.focus_field(window, cx));
        });
    }

    /// Puts a window without a store on `screen` of signing in. The picture tool uses this.
    pub fn set_sign_in_screen(&mut self, screen: SignInScreen, cx: &mut Context<Self>) {
        self.sign_in_preview = Some(screen);
        self.refresh_sign_in(cx);
        cx.notify();
    }

    /// The sign-in screen the window shows, or `None` when it shows the workspace.
    pub(crate) fn sign_in_screen(&self, cx: &App) -> Option<SignInScreen> {
        if self.preview {
            return None;
        }
        if let Some(screen) = &self.sign_in_preview {
            return Some(screen.clone());
        }
        self.store
            .as_ref()
            .and_then(|store| store.read(cx).sign_in_screen())
    }

    /// Shows the sign-in screen for how the store stands now, or shows a file that waited
    /// for the person to sign in.
    fn refresh_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        let Some(screen) = self.sign_in_screen(cx) else {
            if let Some(path) = self.waiting_file.take() {
                self.open_file_from_outside(&path, cx);
            }
            if let Some(kind) = self.waiting_new_file.take() {
                self.ask_new_file(kind, cx);
            }
            return;
        };
        self.close_covers(cx);
        self.close_file(cx);
        if self.sign_in.read(cx).screen() != &screen {
            self.sign_in.update(cx, |view, cx| view.show(screen, cx));
        }
    }

    /// Takes what the sign-in screen says was clicked.
    fn sign_in_event(&mut self, event: &SignInEvent, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        match event {
            SignInEvent::SignIn => {
                tracing::info!("signing in from the sign-in screen");
                store.update(cx, |store, cx| store.sign_in(cx));
            }
            SignInEvent::OpenBrowserAgain => {
                store.update(cx, |store, cx| store.open_browser_again(cx));
            }
            SignInEvent::Cancel => {
                tracing::info!("cancelling signing in");
                store.update(cx, |store, cx| store.cancel_sign_in(cx));
            }
        }
        self.refresh_sign_in(cx);
    }

    /// Which step of the first run the window is on, or `None` when it shows Today.
    fn first_run_step(&self, cx: &App) -> Option<FirstRunStep> {
        if self.preview {
            return None;
        }
        if let Some(step) = self.first_run_preview {
            return Some(step);
        }
        self.store
            .as_ref()
            .and_then(|store| store.read(cx).first_run())
    }

    /// Shows the first-run screen for how the store stands now, and sends the oldest held ask
    /// when nothing keeps it back.
    fn refresh_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        let setup_preview = self.setup_preview.clone();
        self.first_run
            .update(cx, |view, cx| view.set_setup_preview(setup_preview, cx));
        let step = self.first_run_step(cx);
        let previous = self.shown_step;
        self.shown_step = step;
        if step == Some(FirstRunStep::Describe) && previous != Some(FirstRunStep::Describe) {
            self.focus_bar_field(window, cx);
        }
        if let Some(step) = step
            && let Some(screen) = self.first_run_screen(step, cx)
        {
            let differs = self.first_run.read(cx).screen() != &screen;
            if differs {
                self.first_run.update(cx, |view, cx| view.show(screen, cx));
            }
        }
        let describe = step == Some(FirstRunStep::Describe);
        self.bar.update(cx, |bar, cx| {
            bar.set_frameless(describe, cx);
            bar.set_placeholder(describe.then_some(DESCRIBE_HINT), cx);
        });
        self.pump_held(window, cx);
        let failed = self
            .store
            .as_ref()
            .is_some_and(|store| matches!(store.read(cx).phase(), Phase::Failed(_)));
        if self.tour.is_none() && tour_begins(previous, step, self.tour_approved, failed) {
            self.tour_approved = false;
            let today = self
                .store
                .as_ref()
                .map(|store| store.read(cx).today().to_vec())
                .unwrap_or_default();
            let bar_shown = self.sign_in_screen(cx).is_none() && self.ai_allowed(cx);
            let cards = first_run_cards(&self.workspace, &today, bar_shown);
            self.open_tour(cards, 0, window, cx);
        }
        if let Some(store) = self.store.clone() {
            let setup_preview = self.setup_preview.clone();
            setup_preview.update(cx, |preview, cx| {
                preview.refresh(step, &store, window, cx);
            });
        }
    }

    /// Sends the oldest held ask when the workspace is open, the AI is ready and no request
    /// of this window is under way.
    fn pump_held(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.held.is_empty() || self.request.is_some() {
            return;
        }
        let Some(store) = self.store.clone() else {
            return;
        };
        let (open, ai_ready) = {
            let store = store.read(cx);
            (
                matches!(store.phase(), Phase::Open),
                store
                    .ai()
                    .is_some_and(|standing| standing.state == AiState::Ready),
            )
        };
        if !open || !ai_ready {
            return;
        }
        let Some((words, spoken)) = self.held.pop_front() else {
            return;
        };
        let before = attention::asking_ids(store.read(cx).today());
        let sent = store.update(cx, |store, cx| {
            store.say(words.clone(), Vec::new(), spoken, cx)
        });
        match sent {
            Ok(request) => {
                self.request = Some(request);
                self.request_words = Some(words.clone());
                self.asking_before = before;
            }
            Err(_) => {
                tracing::warn!("a held ask could not be sent");
                self.held.push_front((words, spoken));
            }
        }
    }

    /// Takes what the first-run screen says was clicked.
    fn first_run_event(
        &mut self,
        event: &FirstRunEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FirstRunEvent::Connect => {
                tracing::info!("asking to set the AI up from the first run");
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| {
                        if store.ais().len() > 1
                            && let Some(adapter) = store.chosen_ai().map(str::to_string)
                        {
                            store.pick_ai_and_set_up(&adapter, cx);
                        } else {
                            store.set_up(cx);
                        }
                    });
                }
            }
            FirstRunEvent::Cancel => {
                tracing::info!("asking to stop setting the AI up from the first run");
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.stop_set_up(cx));
                }
            }
            FirstRunEvent::OpenSettings => self.open_settings_on(Some(SettingsPart::Ai), cx),
            FirstRunEvent::Approve => {
                let changing = self
                    .store
                    .as_ref()
                    .is_some_and(|store| store.read(cx).is_changing_setup());
                if !changing {
                    tracing::info!("approving what the first run prepared");
                    self.tour_approved = true;
                    if let Some(store) = self.store.clone() {
                        store.update(cx, |store, cx| store.approve_all(cx));
                    }
                }
            }
            FirstRunEvent::Pick(adapter) => {
                tracing::info!(agent = %adapter, "picking an AI from the first run");
                if let Some(store) = self.store.clone() {
                    let adapter = adapter.clone();
                    store.update(cx, |store, cx| store.pick_ai(&adapter, cx));
                }
            }
            FirstRunEvent::Continue => {
                tracing::info!("continuing with the picked AI from the first run");
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| {
                        if let Some(adapter) = store.chosen_ai().map(str::to_string) {
                            store.pick_ai(&adapter, cx);
                        }
                    });
                }
            }
            FirstRunEvent::Stop => {
                tracing::info!("stopping the first run request");
                self.stop_request(cx);
            }
            FirstRunEvent::Ask(words) => {
                if self.first_run_step(cx) == Some(FirstRunStep::Ready) {
                    self.ask_change(words.clone(), window, cx);
                }
            }
        }
        self.refresh_first_run(window, cx);
    }

    /// Asks the AI for `words` as a change to the workspace, from the Ready screen's field.
    /// The request goes on in the conversation the build ran in, with nothing in view.
    fn ask_change(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let (old_lines, changing, approving) = {
            let checking = store.read(cx);
            (
                waiting_lines(checking.today()),
                checking.is_changing_setup(),
                checking.is_approving_all(),
            )
        };
        if changing || approving {
            return;
        }
        self.ready_old_lines = Some(old_lines);
        self.ready_answer = None;
        self.ready_lit.clear();
        let sent = store.update(cx, |store, cx| {
            store.say(words.clone(), Vec::new(), false, cx)
        });
        match sent {
            Ok(request) => {
                self.request = Some(request);
                self.request_words = Some(words);
                self.asking_before.clear();
            }
            Err(reason) => {
                tracing::warn!("a change asked for from the ready screen could not be sent");
                self.ready_old_lines = None;
                self.ready_answer = Some(ReadyAnswer::Failed(reason));
            }
        }
        self.refresh_first_run(window, cx);
    }

    /// The screen the first run shows for `step`, or `None` when the window has no store.
    fn first_run_screen(&self, step: FirstRunStep, cx: &App) -> Option<FirstRunScreen> {
        let store = self.store.as_ref()?.read(cx);
        let screen = match step {
            FirstRunStep::Connect => FirstRunScreen::Connect(connect_screen_state(store)),
            FirstRunStep::Describe => {
                if matches!(store.phase(), Phase::Opening | Phase::Restarting)
                    && !self.held.is_empty()
                {
                    let words = if matches!(store.phase(), Phase::Restarting) {
                        "Starting Blank again"
                    } else {
                        "Opening your workspace"
                    };
                    FirstRunScreen::Build {
                        rows: vec![FirstRunRow {
                            state: FirstRunRowState::Working,
                            words: words.to_string(),
                        }],
                        foot: None,
                        pane: PaneContent::NothingYet { working: true },
                    }
                } else {
                    FirstRunScreen::Describe {
                        note: describe_note(store.today(), store.turns()),
                    }
                }
            }
            FirstRunStep::Build => {
                let turn = store.turns().last();
                let status = turn
                    .map(|turn| status_words(turn).to_string())
                    .unwrap_or_else(|| "Thinking".to_string());
                let (rows, foot) = match turn {
                    Some(turn) if !turn.steps.is_empty() => {
                        let mut seen_open = false;
                        let mut rows: Vec<FirstRunRow> = turn
                            .steps
                            .iter()
                            .map(|step| {
                                let state = if step.done {
                                    FirstRunRowState::Done
                                } else if !seen_open {
                                    seen_open = true;
                                    FirstRunRowState::Working
                                } else {
                                    FirstRunRowState::Later
                                };
                                FirstRunRow {
                                    state,
                                    words: step.name.clone(),
                                }
                            })
                            .collect();
                        let done = turn.steps.iter().filter(|step| step.done).count();
                        if done == turn.steps.len() {
                            rows.push(FirstRunRow {
                                state: FirstRunRowState::Working,
                                words: status,
                            });
                        }
                        let steps = turn.steps.len();
                        let foot = BuildFoot {
                            progress: (done as f32 + 0.4) / (steps as f32 + 0.6),
                            count: Some(format!("{done} of {steps}")),
                            started: turn.started,
                            quiet: turn.quiet,
                        };
                        (rows, foot)
                    }
                    _ => {
                        let rows = vec![FirstRunRow {
                            state: FirstRunRowState::Working,
                            words: status,
                        }];
                        let foot = BuildFoot {
                            progress: 0.04,
                            count: None,
                            started: turn.and_then(|turn| turn.started),
                            quiet: turn.and_then(|turn| turn.quiet),
                        };
                        (rows, foot)
                    }
                };
                let pane = match turn.and_then(|turn| turn.preview.as_deref()) {
                    Some(preview) => PaneContent::Preview {
                        preview: preview.clone(),
                        working: true,
                    },
                    None => PaneContent::NothingYet { working: true },
                };
                FirstRunScreen::Build {
                    rows,
                    foot: Some(foot),
                    pane,
                }
            }
            FirstRunStep::Ready => {
                let rows = waiting_lines(store.today())
                    .into_iter()
                    .map(|words| FirstRunRow {
                        state: FirstRunRowState::Done,
                        words,
                    })
                    .collect();
                let pane = match store
                    .turns()
                    .last()
                    .and_then(|turn| turn.preview.as_deref())
                {
                    Some(preview) => PaneContent::Preview {
                        preview: preview.clone(),
                        working: false,
                    },
                    None => PaneContent::NothingYet { working: false },
                };
                FirstRunScreen::Ready {
                    rows,
                    approving: store.is_approving_all(),
                    pane,
                    changing: store.is_changing_setup(),
                    said: self.ready_said,
                    answer: self.ready_answer.clone(),
                    lit: self.ready_lit.clone(),
                }
            }
        };
        Some(screen)
    }

    /// Whether the top bar should say that the AI is not connected.
    fn notice_needed(&self, cx: &App) -> bool {
        if !self.ai_allowed(cx) {
            return false;
        }
        if let Some(store) = &self.store {
            let store = store.read(cx);
            if store.is_on_cloud()
                && store
                    .cloud_workspace()
                    .is_some_and(|workspace| workspace.role == blank_client::Role::Member)
            {
                return false;
            }
        }
        let state = if let Some(store) = &self.store {
            let store = store.read(cx);
            if matches!(store.phase(), Phase::Failed(_)) {
                None
            } else {
                store.ai().map(|standing| standing.state)
            }
        } else {
            self.standing.as_ref().map(|standing| standing.state)
        };
        matches!(state, Some(AiState::NotSignedIn | AiState::NotInstalled))
    }

    /// What Settings shows: whether Blank is connected, how the AI stands, and whether a
    /// look at it is under way.
    fn settings_values(&self, cx: &App) -> SettingsValues {
        let update = self.update_status(cx);
        if let Some(store) = &self.store {
            let store = store.read(cx);
            let connected = !matches!(store.phase(), Phase::Failed(_));
            let setup = store.setup();
            let (can_install, can_sign_in, step, failure) = if connected {
                (
                    setup.can_install,
                    setup.can_sign_in,
                    setup.step.map(setup_step),
                    setup.failed.map(setup_failure),
                )
            } else {
                (false, false, None, None)
            };
            SettingsValues {
                prices: self.prices,
                connected,
                ai: if connected {
                    store.ai().map(ai_details)
                } else {
                    None
                },
                account: account_details(store.account()),
                checking: connected && store.is_looking(),
                can_install,
                can_sign_in,
                setup: step,
                failure,
                starting: connected && store.is_setting_up(),
                cancelling: connected && store.is_stopping_set_up(),
                update,
            }
        } else {
            let ai = self.standing.as_ref().map(ai_details);
            let connected = ai.is_some();
            let setup = &self.setup;
            let (can_install, can_sign_in, step, failure) = if connected {
                (
                    setup.can_install,
                    setup.can_sign_in,
                    setup.step.map(setup_step),
                    setup.failed.map(setup_failure),
                )
            } else {
                (false, false, None, None)
            };
            SettingsValues {
                prices: self.prices,
                connected,
                ai,
                account: None,
                checking: false,
                can_install,
                can_sign_in,
                setup: step,
                failure,
                starting: false,
                cancelling: false,
                update,
            }
        }
    }

    /// What the `Your data` part of Settings shows, when the business is on this computer.
    fn settings_data(&self, cx: &App) -> Option<DataState> {
        let store = self.store.as_ref()?.read(cx);
        if store.is_on_cloud() {
            return None;
        }
        if let Some(path) = &self.waiting_copy {
            let file = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("this file")
                .to_string();
            return Some(DataState::Asking { file });
        }
        if self
            .copy_origin
            .is_some_and(|origin| origin != CopyOrigin::EndedOpen)
        {
            return Some(DataState::Opening);
        }
        if let Some(problem) = self.settings_problem {
            return Some(DataState::Problem(problem));
        }
        Some(DataState::Idle)
    }

    /// Gives the open Settings view the values from the store again.
    fn refresh_settings(&mut self, cx: &mut Context<Self>) {
        if !self.settings.is_open() {
            return;
        }
        let values = self.settings_values(cx);
        let cloud = self
            .store
            .as_ref()
            .map(|store| store.read(cx).cloud_snapshot());
        if let Some(open) = self.settings.get() {
            open.view.update(cx, |view, cx| view.show(values, cx));
            let mailbox = self
                .store
                .as_ref()
                .and_then(|store| store.read(cx).mailbox().cloned());
            open.view.update(cx, |view, cx| view.show_mail(mailbox, cx));
            if let Some(cloud) = cloud {
                open.view.update(cx, |view, cx| view.show_cloud(cloud, cx));
            }
            let (paid, plan) = match &self.store {
                Some(store) => {
                    let store = store.read(cx);
                    (store.pays_cloud(), store.cloud_plan())
                }
                None => (self.cloud_plan_preview.is_some(), self.cloud_plan_preview),
            };
            open.view
                .update(cx, |view, cx| view.set_cloud_plan(paid, plan, cx));
            if let Some(store) = &self.store {
                let store = store.read(cx);
                let code_box = CodeBox {
                    needed: store.ai_code_needed(),
                    sending: store.ai_code_sending(),
                    sent: store.ai_code_sent(),
                    port_taken: store.ai_page_blocked(),
                };
                open.view
                    .update(cx, |view, cx| view.show_code_box(code_box, cx));
            }
            let data = self.settings_data(cx);
            open.view.update(cx, |view, cx| view.show_data(data, cx));
        }
        let needs_settings = self
            .settings
            .get()
            .is_some_and(|open| open.view.read(cx).needs_settings());
        if needs_settings {
            self.load_settings(cx);
        }
    }

    /// Asks the store for the AI's model and effort choices and gives them to the open
    /// Settings view.
    fn load_settings(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.settings.get() else {
            return;
        };
        if !open.view.read(cx).needs_settings() {
            return;
        }
        let Some(asked) = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).settings(cx))
        else {
            return;
        };
        let view = open.view.clone();
        view.update(cx, |view, _| view.loading_settings());
        cx.spawn(async move |_this, cx| {
            let result = asked.await;
            view.update(cx, |view, cx| match result {
                Ok(settings) => view.show_choices(settings, cx),
                Err(_) => {
                    if view.settings_failed(cx) {
                        tracing::warn!("the AI's choices could not be read");
                    }
                }
            });
        })
        .detach();
    }

    /// The name the back link of Settings shows: what is on top of the window.
    fn back_title(&self, cx: &App) -> String {
        match self.sheets.last() {
            Some(open) => open
                .view
                .read(cx)
                .shown()
                .map(|sheet| sheet.title.clone())
                .unwrap_or_else(|| "Back".to_string()),
            None => self.place_title(),
        }
    }

    /// Opens Settings over what the window shows, on WhatsApp when it shows that. Does
    /// nothing while Settings is open.
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        if self.whatsapp.is_open() {
            self.open_in_whatsapp(crate::whatsapp::Place::Numbers, cx);
            return;
        }
        self.open_settings_on(None, cx);
    }

    /// Opens Settings over what the window shows, on `part` when something asked for it.
    /// Does nothing while Settings is open.
    pub fn open_settings_on(&mut self, part: Option<SettingsPart>, cx: &mut Context<Self>) {
        if self.preview
            || self.settings.is_open()
            || self.moving.is_some()
            || self.sign_in_screen(cx).is_some()
        {
            return;
        }
        tracing::info!("settings opened");
        let part = part.or_else(|| self.notice_needed(cx).then_some(SettingsPart::Ai));
        if self.mail.is_open() {
            self.mail.close(cx);
        }
        self.put_whatsapp_under_settings();
        if let Some(store) = &self.store {
            store.update(cx, |store, cx| {
                store.look_again(cx);
                store.ask_prices(cx);
                store.cloud_refresh(cx);
            });
        }
        let back = if self.whatsapp_is_under_settings() {
            "WhatsApp".to_string()
        } else {
            self.back_title(cx)
        };
        let values = self.settings_values(cx);
        let pane = self.whatsapp.settings_pane(cx);
        let view = cx.new(|cx| SettingsView::new(back, cx));
        view.update(cx, |view, cx| {
            view.set_whatsapp(pane);
            view.show(values, cx);
            if let Some(part) = part {
                view.open_on(part, cx);
            }
        });
        let events = cx.subscribe(&view, |this, _, event: &SettingsEvent, cx| {
            this.settings_event(event, cx);
        });
        self.settings.show(ShownSettings {
            view,
            _events: events,
        });
        self.refresh_settings(cx);
        self.load_settings(cx);
        cx.notify();
    }

    /// Closes Settings and shows what was under it. Does nothing while Settings is closed.
    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = &self.store {
            store.update(cx, |store, cx| store.cancel_payment_wait(cx));
        }
        if self.upgrade.is_open() {
            self.upgrade.close(cx);
        }
        if self.settings.is_open() {
            self.settings.close(cx);
            self.whatsapp_after_settings(cx);
            self.screen_still();
            self.skip_hidden_pane();
            self.refocus_window = true;
        }
    }

    /// Closes the file, the sheets and the pane, for a view that takes the whole window.
    fn make_room(&mut self, cx: &mut Context<Self>) {
        self.close_file(cx);
        self.sheets.clear();
        if self.pane_leave.is_open() {
            self.pane_leave.close(cx);
        }
        self.pane_leaving = false;
        self.pane_opening = false;
    }

    /// Opens the mailbox as a view of its own. Does nothing while it is open or while
    /// another screen holds the window.
    pub fn open_mail(&mut self, cx: &mut Context<Self>) {
        if self.preview
            || self.mail.is_open()
            || self.moving.is_some()
            || self.sign_in_screen(cx).is_some()
        {
            return;
        }
        self.close_covers(cx);
        self.make_room(cx);
        let view = cx.new(MailView::new);
        let connect = cx.new(MailConnectView::new);
        if let Some(store) = self.store.clone() {
            view.update(cx, |view, cx| view.set_store(store.clone(), cx));
            connect.update(cx, |view, cx| view.set_store(store.clone(), cx));
            if store.read(cx).mailbox().is_none() {
                store.update(cx, |store, cx| store.read_mail(cx));
            }
        }
        let events = cx.subscribe(&view, |this, _, event: &MailViewEvent, cx| {
            this.mail_view_event(event, cx);
        });
        self.mail.show(ShownMail {
            view,
            connect,
            connecting_again: false,
            _events: events,
        });
        self.refresh_mail(cx);
        cx.notify();
    }

    /// Opens the mailbox and one of its threads, in Inbox or Sent.
    fn open_thread_in_mail(&mut self, thread: i64, folder: MailFolder, cx: &mut Context<Self>) {
        if !self.mail.is_open() {
            self.open_mail(cx);
        }
        if let Some(open) = self.mail.get() {
            open.view
                .update(cx, |view, cx| view.open_thread_in(thread, folder, cx));
        }
    }

    /// Closes the mailbox and shows the workspace under it.
    pub fn close_mail(&mut self, cx: &mut Context<Self>) {
        if self.mail.is_open() {
            self.mail.close(cx);
            self.screen_still();
            self.skip_hidden_pane();
            self.refocus_window = true;
        }
    }

    /// Gives a window without a store the mailbox it shows. The picture tool uses this.
    pub fn set_mail_preview(&mut self, mailbox: Mailbox, cx: &mut Context<Self>) {
        self.mail_preview = Some(mailbox.clone());
        if let Some(open) = self.mail.get() {
            open.view
                .update(cx, |view, cx| view.show(mailbox.clone(), cx));
            open.connect.update(cx, |view, cx| view.show(mailbox, cx));
        }
        cx.notify();
    }

    /// Opens the mailbox on one thread, as a row on Today asks.
    pub fn open_mail_to(&mut self, thread: i64, cx: &mut Context<Self>) {
        self.open_mail(cx);
        if let Some(open) = self.mail.get() {
            open.view
                .update(cx, |view, cx| view.open_thread(thread, cx));
        }
        cx.notify();
    }

    /// Gives the open mailbox and connect screen how the mailbox stands.
    fn refresh_mail(&mut self, cx: &mut Context<Self>) {
        let Some(mailbox) = self
            .store
            .as_ref()
            .and_then(|store| store.read(cx).mailbox().cloned())
        else {
            return;
        };
        if let Some(open) = self.mail.get() {
            open.view
                .update(cx, |view, cx| view.show(mailbox.clone(), cx));
            open.connect.update(cx, |view, cx| view.show(mailbox, cx));
        }
    }

    /// Takes what the mail screen asks the window to do.
    fn mail_view_event(&mut self, event: &MailViewEvent, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        match event {
            MailViewEvent::Write(draft) => self.open_mail_write(draft.clone(), cx),
            MailViewEvent::ConnectAgain => {
                if let Some(open) = self.mail.get_mut() {
                    open.connecting_again = true;
                    cx.notify();
                }
            }
        }
    }

    /// Opens the writing window with `draft` filled in.
    pub fn open_mail_write(&mut self, draft: MailDraft, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        self.mail_write.update(cx, |view, cx| view.open(draft, cx));
        cx.notify();
    }

    /// Opens the writing window for an email action, or Email when the person has no
    /// mailbox yet.
    fn compose_mail(&mut self, draft: MailDraft, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        let connected = self.store.as_ref().is_some_and(|store| {
            matches!(store.read(cx).mailbox(), Some(Mailbox::Connected { .. }))
        });
        if connected {
            self.open_mail_write(draft, cx);
        } else {
            self.open_mail(cx);
        }
    }

    /// Takes what the writing window says.
    fn mail_write_event(&mut self, event: &MailWriteEvent, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        match event {
            MailWriteEvent::Closed => {}
            // The mail notice brings a sent email into the mailbox.
            MailWriteEvent::Sent(_) => self.show_toast("Sent.", ToastTone::Good, None, cx),
        }
    }

    /// The mailbox view, when it is open.
    pub fn mail(&self) -> Option<&Entity<MailView>> {
        self.mail.get().map(|open| &open.view)
    }

    /// The writing window that floats over every view of the window.
    pub fn mail_write(&self) -> &Entity<MailWriteView> {
        &self.mail_write
    }

    /// Opens the upgrade page over Settings from the known prices. Does nothing when prices
    /// are not known or Settings is not open.
    pub fn open_upgrade(&mut self, cx: &mut Context<Self>) {
        if self.upgrade.is_open() || !self.settings.is_open() {
            return;
        }
        let Some(prices) = self.prices else {
            return;
        };
        let mut state = UpgradeState::new(prices);
        if let Some(seats) = self.upgrade_seats {
            state.seats = prices.clamp_seats(seats);
        }
        if !prices.open && self.interest == Some(state.seats) {
            state.payment = PaymentState::Registered;
        }
        let view = cx.new(|cx| UpgradeView::new(prices, cx));
        view.update(cx, |view, cx| view.show(state, cx));
        let events = cx.subscribe(&view, |this, _, event: &UpgradeEvent, cx| {
            this.upgrade_event(event, cx);
        });
        self.upgrade.show(ShownUpgrade {
            view,
            state,
            _events: events,
        });
        cx.notify();
    }

    /// Closes the upgrade page and shows Settings again. Does nothing when it is closed.
    pub fn close_upgrade(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = &self.store {
            store.update(cx, |store, cx| store.cancel_payment_wait(cx));
        }
        if self.upgrade.is_open() {
            self.upgrade.close(cx);
            self.settings.skip_next_appear();
            self.refocus_window = true;
        }
    }

    /// Tells the window the prices for Cloud. Once they are known, Settings shows its Plan
    /// part and the upgrade page can open.
    pub fn set_prices(&mut self, prices: Prices, cx: &mut Context<Self>) {
        self.prices = Some(prices);
        if let Some(open) = self.upgrade.get() {
            let state = UpgradeState {
                prices,
                seats: prices.clamp_seats(open.state.seats),
                payment: if prices.open == open.state.prices.open {
                    open.state.payment
                } else {
                    PaymentState::Ready
                },
            };
            self.show_upgrade_state(state, cx);
        } else if let Some(seats) = self.upgrade_seats {
            self.upgrade_seats = Some(prices.clamp_seats(seats));
        }
        self.refresh_settings(cx);
        cx.notify();
    }

    /// Sets the number of seats on the open upgrade page, within what the prices allow.
    pub fn set_upgrade_seats(&mut self, seats: u32, cx: &mut Context<Self>) {
        if let Some(open) = self.upgrade.get() {
            let state = UpgradeState {
                seats: open.state.prices.clamp_seats(seats),
                ..open.state
            };
            self.show_upgrade_state(state, cx);
        } else if let Some(prices) = self.prices {
            self.upgrade_seats = Some(prices.clamp_seats(seats));
        }
    }

    /// Shows the upgrade page waiting for the payment in the browser.
    pub fn show_upgrade_waiting(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.upgrade.get() {
            let state = UpgradeState {
                payment: PaymentState::Waiting,
                ..open.state
            };
            self.show_upgrade_state(state, cx);
        }
    }

    /// Brings the upgrade page back from waiting as it was, with no problem line.
    pub fn finish_upgrade_waiting(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.upgrade.get() {
            let state = UpgradeState {
                payment: PaymentState::Ready,
                ..open.state
            };
            self.show_upgrade_state(state, cx);
        }
    }

    /// Brings the upgrade page back from waiting with the line that the payment page
    /// could not be opened.
    pub fn fail_upgrade_payment(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.upgrade.get() {
            let state = UpgradeState {
                payment: PaymentState::Unreachable,
                ..open.state
            };
            self.show_upgrade_state(state, cx);
        }
    }

    /// Shows the upgrade page while the interest in Cloud is on its way to us.
    pub fn show_upgrade_registering(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.upgrade.get() {
            let state = UpgradeState {
                payment: PaymentState::Registering,
                ..open.state
            };
            self.show_upgrade_state(state, cx);
        }
    }

    /// Shows whether the interest in `seats` seats reached us, when the upgrade page still
    /// waits for that.
    pub fn finish_upgrade_registering(
        &mut self,
        seats: u32,
        arrived: bool,
        cx: &mut Context<Self>,
    ) {
        if arrived {
            self.interest = Some(seats);
        }
        if let Some(open) = self.upgrade.get()
            && open.state.payment == PaymentState::Registering
        {
            let state = UpgradeState {
                payment: if arrived {
                    PaymentState::Registered
                } else {
                    PaymentState::NotRegistered
                },
                ..open.state
            };
            self.show_upgrade_state(state, cx);
        }
    }

    /// Shows `state` on the open upgrade page and keeps it as the window's own.
    fn show_upgrade_state(&mut self, state: UpgradeState, cx: &mut Context<Self>) {
        if let Some(open) = self.upgrade.get_mut() {
            open.state = state;
            open.view.update(cx, |view, cx| view.show(state, cx));
            self.upgrade_seats = Some(state.seats);
            cx.notify();
        }
    }

    /// Opens the moving screen at its first step over everything else and closes Settings.
    /// Does nothing when the moving screen is already open.
    pub fn show_moving(&mut self, cx: &mut Context<Self>) {
        if self.moving.is_some() {
            return;
        }
        self.close_covers(cx);
        let view = cx.new(MovingView::new);
        let events = cx.subscribe(&view, |this, _, event: &MovingEvent, cx| {
            this.moving_event(event, cx);
        });
        self.moving = Some(ShownMoving {
            view,
            state: MovingState::new(),
            _events: events,
        });
        cx.notify();
    }

    /// Whether the moving screen is open in this window.
    pub fn has_moving(&self) -> bool {
        self.moving.is_some()
    }

    /// Closes the moving screen and shows Blank as it was.
    pub fn close_moving(&mut self, cx: &mut Context<Self>) {
        if self.moving.take().is_some() {
            self.screen_still();
            self.skip_hidden_pane();
            cx.notify();
        }
    }

    /// Moves the open moving screen to `step`.
    pub fn set_moving_step(&mut self, step: MovingStep, cx: &mut Context<Self>) {
        if let Some(open) = &self.moving {
            let mut state = open.state.clone();
            state.set_step(step);
            self.show_moving_state(state, cx);
        }
    }

    /// Shows how many files the open moving screen has copied.
    pub fn set_moving_files(&mut self, copied: u64, total: u64, cx: &mut Context<Self>) {
        if let Some(open) = &self.moving {
            let mut state = open.state.clone();
            state.set_files(copied, total);
            self.show_moving_state(state, cx);
        }
    }

    /// Stops the open moving screen at its current step with `reason`.
    pub fn fail_moving(&mut self, reason: MovingFailure, cx: &mut Context<Self>) {
        if let Some(open) = &self.moving {
            let mut state = open.state.clone();
            state.fail(reason);
            self.show_moving_state(state, cx);
        }
    }

    /// Shows `state` on the open moving screen and keeps it as the window's own.
    pub fn show_moving_state(&mut self, state: MovingState, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.moving {
            open.state = state.clone();
            open.view.update(cx, |view, cx| view.show(state, cx));
            cx.notify();
        }
    }

    /// Takes what the moving screen says was clicked.
    fn moving_event(&mut self, event: &MovingEvent, cx: &mut Context<Self>) {
        match event {
            MovingEvent::TryAgain => {
                if let Some(store) = &self.store
                    && store.read(cx).has_move_run()
                {
                    store.update(cx, |store, cx| store.retry_move(cx));
                    return;
                }
                if let Some(open) = &self.moving {
                    let mut state = open.state.clone();
                    state.retry();
                    self.show_moving_state(state, cx);
                }
            }
            MovingEvent::GoBack => {
                if let Some(store) = &self.store
                    && store.read(cx).has_move_run()
                {
                    store.update(cx, |store, cx| store.give_up_move(cx));
                    return;
                }
                self.close_moving(cx);
            }
        }
    }

    /// Takes what the upgrade page says was clicked.
    fn upgrade_event(&mut self, event: &UpgradeEvent, cx: &mut Context<Self>) {
        match event {
            UpgradeEvent::Back => self.close_upgrade(cx),
            UpgradeEvent::Changed(state) => {
                if let Some(open) = self.upgrade.get_mut() {
                    open.state = *state;
                    self.upgrade_seats = Some(state.seats);
                }
                cx.notify();
            }
            UpgradeEvent::Continue(state) => {
                if let Some(open) = self.upgrade.get_mut() {
                    open.state = *state;
                    self.upgrade_seats = Some(state.seats);
                }
                if let Some(store) = &self.store {
                    store.update(cx, |store, cx| store.begin_payment_wait(cx));
                    let asked = crate::moving_up::checkout(store.clone(), state.seats, cx);
                    cx.spawn(async move |this, cx| {
                        if matches!(asked.await, crate::moving_up::CheckoutResult::Failed) {
                            this.update(cx, |this, cx| {
                                if let Some(store) = &this.store {
                                    store.update(cx, |store, cx| store.fail_payment_wait(cx));
                                }
                                this.fail_upgrade_payment(cx);
                            })
                            .ok();
                        }
                    })
                    .detach();
                }
                cx.notify();
            }
            UpgradeEvent::Register(state) => {
                let seats = state.seats;
                if let Some(open) = self.upgrade.get_mut() {
                    open.state = *state;
                    self.upgrade_seats = Some(seats);
                }
                if let Some(store) = &self.store {
                    let told = crate::moving_up::register_interest(store, seats, cx);
                    cx.spawn(async move |this, cx| {
                        let arrived = told.await;
                        this.update(cx, |this, cx| {
                            this.finish_upgrade_registering(seats, arrived, cx);
                        })
                        .ok();
                    })
                    .detach();
                }
                cx.notify();
            }
            UpgradeEvent::Cancel(state) => {
                if let Some(open) = self.upgrade.get_mut() {
                    open.state = *state;
                    self.upgrade_seats = Some(state.seats);
                }
                if let Some(store) = &self.store {
                    store.update(cx, |store, cx| store.cancel_payment_wait(cx));
                }
                cx.notify();
            }
        }
    }

    /// Shows the file at `path` in the window's editor view. Does nothing when this window
    /// already shows that file.
    pub fn show_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if self
            .file
            .as_ref()
            .is_some_and(|open| open.view.read(cx).path() == path)
        {
            return;
        }
        tracing::info!("a file opened in the editor view");
        let back = self.back_title(cx);
        let view = cx.new(|cx| FileView::new(back, path, cx));
        let events = cx.subscribe(&view, |this, _, event: &FileEvent, cx| {
            this.file_event(event, cx);
        });
        self.file = Some(ShownFile {
            view,
            _events: events,
        });
        if self.file_work_active {
            self.lock_shown_file(cx);
        }
        self.send_waiting_ask(cx);
        cx.notify();
    }

    /// Shows the file `value` of the row `at` from Cloud in the window's editor view.
    pub fn show_cloud_file(&mut self, at: &SheetRef, value: &str, cx: &mut Context<Self>) {
        if self.file.as_ref().is_some_and(|open| {
            let view = open.view.read(cx);
            view.row_file()
                .is_some_and(|(row, shown)| row == at && shown == value)
        }) {
            return;
        }
        tracing::info!("a Cloud row's file opened in the editor view");
        let back = self.back_title(cx);
        let view = cx.new(|cx| FileView::cloud(back, at, value, cx));
        let events = cx.subscribe(&view, |this, _, event: &FileEvent, cx| {
            this.file_event(event, cx);
        });
        self.file = Some(ShownFile {
            view,
            _events: events,
        });
        if self.file_work_active {
            self.lock_shown_file(cx);
        }
        self.send_waiting_ask(cx);
        cx.notify();
    }

    /// Shows a new file at `path` in the window's file screen, which makes it as an empty file
    /// before opening it.
    pub(crate) fn show_new_file(&mut self, path: &Path, cx: &mut Context<Self>) {
        tracing::info!("a new file opened in the editor view");
        let back = self.back_title(cx);
        let view = cx.new(|cx| FileView::new_file(back, path, cx));
        let events = cx.subscribe(&view, |this, _, event: &FileEvent, cx| {
            this.file_event(event, cx);
        });
        self.file = Some(ShownFile {
            view,
            _events: events,
        });
        if self.file_work_active {
            self.lock_shown_file(cx);
        }
        self.send_waiting_ask(cx);
        cx.notify();
    }

    /// Shows a file handed to this window from outside it: the menu, a drop, the command
    /// line, Finder or a second start. A file that cannot be shown is told in a toast, and
    /// a file handed over on the sign-in screen waits until the person is signed in.
    pub fn open_file_from_outside(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.sign_in_screen(cx).is_some() {
            self.waiting_file = Some(path.to_path_buf());
            return;
        }
        let path = path.to_path_buf();
        let check = cx.background_spawn(async move {
            let is_file = std::fs::metadata(&path).is_ok_and(|meta| meta.is_file());
            (path, is_file)
        });
        cx.spawn(async move |this, cx| {
            let (path, is_file) = check.await;
            this.update(cx, |this, cx| {
                if this.sign_in_screen(cx).is_some() {
                    this.waiting_file = Some(path);
                    return;
                }
                if !is_file {
                    this.show_toast("Blank could not find this file.", ToastTone::Bad, None, cx);
                } else if restore::is_copy_file(&path) {
                    let moving = this
                        .store
                        .as_ref()
                        .is_some_and(|store| store.read(cx).has_move_run());
                    if moving || this.is_on_cloud(cx) {
                        this.show_toast(
                            "This is a copy of a business. It opens in the free version of Blank.",
                            ToastTone::Plain,
                            None,
                            cx,
                        );
                    } else {
                        this.request_copy_chosen(path, CopyOrigin::Outside, cx);
                    }
                } else if blank_editor_wire::FileKind::from_path(&path).is_none() {
                    this.show_toast(
                        "Blank cannot open this kind of file yet.",
                        ToastTone::Bad,
                        None,
                        cx,
                    );
                } else {
                    this.show_file(&path, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts a window without an editor on `preview` of the file view. The picture tool uses
    /// this.
    pub fn set_file_preview(&mut self, preview: FilePreview, cx: &mut Context<Self>) {
        let back = self.back_title(cx);
        let view = cx.new(|cx| FileView::preview(back, preview, cx));
        let events = cx.subscribe(&view, |this, _, event: &FileEvent, cx| {
            this.file_event(event, cx);
        });
        self.file = Some(ShownFile {
            view,
            _events: events,
        });
        self.send_waiting_ask(cx);
        cx.notify();
    }

    /// Closes the file shown in the editor view, when one is shown.
    pub fn close_file(&mut self, cx: &mut Context<Self>) {
        if self.file.take().is_some() {
            self.screen_still();
            self.skip_hidden_pane();
            cx.notify();
        }
        self.file_work = None;
        self.send_waiting_ask(cx);
    }

    /// Locks the file the window shows while the running request uses a file tool.
    fn lock_shown_file(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &self.file {
            let view = open.view.clone();
            view.update(cx, |view, cx| view.begin_file_work(cx));
            self.file_work = Some(view.downgrade());
        }
    }

    /// Starts keeping the open file hands off because the running request uses a file tool.
    fn start_file_work(&mut self, cx: &mut Context<Self>) {
        if self.file_work_active {
            return;
        }
        self.file_work_active = true;
        self.lock_shown_file(cx);
    }

    /// Tells the locked file view that the request ended and may have changed its file.
    fn end_file_work(&mut self, cx: &mut Context<Self>) {
        if !self.file_work_active {
            return;
        }
        self.file_work_active = false;
        if let Some(view) = self.file_work.take().and_then(|view| view.upgrade()) {
            view.update(cx, |view, cx| view.end_file_work(cx));
        }
    }

    /// Takes what the file view tells the window.
    fn file_event(&mut self, event: &FileEvent, cx: &mut Context<Self>) {
        match event {
            FileEvent::Back => self.close_file(cx),
            FileEvent::SaveFinished { saved } => {
                let saving = self
                    .store
                    .as_ref()
                    .is_some_and(|store| store.read(cx).move_save_pending(cx.entity().entity_id()));
                if saving {
                    let saved = *saved;
                    if let Some(store) = &self.store {
                        let id = cx.entity().entity_id();
                        store.update(cx, |store, cx| store.prepare_save_done(id, saved, cx));
                    }
                    if saved {
                        self.close_file(cx);
                    } else {
                        if self.settings.is_open() {
                            self.settings.close(cx);
                        }
                        if self.upgrade.is_open() {
                            self.upgrade.close(cx);
                        }
                        cx.notify();
                    }
                } else {
                    self.file_save_finished(*saved, cx);
                }
            }
            FileEvent::MakeFailed => {
                self.close_file(cx);
                self.show_toast(crate::new_file::COULD_NOT_MAKE, ToastTone::Bad, None, cx);
            }
            FileEvent::Toast { words, tone } => {
                self.show_toast(*words, *tone, None, cx);
            }
        }
    }

    /// Takes the editor's answer to a save that an ask or a restart waited for.
    fn file_save_finished(&mut self, saved: bool, cx: &mut Context<Self>) {
        if let Some(pending) = self.pending_ask.take() {
            if saved {
                self.pending_ask = Some(pending);
                self.send_waiting_ask(cx);
            } else {
                let cloud = pending.cloud;
                cx.spawn(async move |this, cx| {
                    this.update_in(cx, |this, window, cx| {
                        this.bar.update(cx, |bar, cx| {
                            bar.restore(window, cx);
                            if cloud {
                                bar.set_failed(
                                    "Blank could not save the open file. Try again in a moment.",
                                    window,
                                    cx,
                                );
                            }
                        });
                    })
                    .ok();
                })
                .detach();
            }
        }
        if self.pending_restart.take().is_some() {
            if saved {
                self.install_update(cx);
            } else {
                if let Some(updates) = self.updates.clone() {
                    updates.update(cx, |updates, cx| updates.cancel_restart(cx));
                }
                self.restart_asked = false;
                self.show_toast("Blank could not save this file.", ToastTone::Bad, None, cx);
            }
        }
        if let Some(pending) = self.pending_copy.take() {
            if saved {
                self.continue_copy_action(pending.action, cx);
            } else {
                self.copy_action_unsaved(cx);
            }
        }
    }

    /// Restarts into the downloaded update, saving the open file first the way an ask does.
    pub fn restart_into_update(&mut self, cx: &mut Context<Self>) {
        let Some(updates) = self.updates.clone() else {
            return;
        };
        if !updates.update(cx, |updates, cx| updates.begin_restart(cx)) {
            return;
        }
        self.restart_asked = true;
        let saving = self.file.as_ref().and_then(|open| {
            let view = open.view.read(cx);
            (view.is_open() && view.needs_save()).then(|| open.view.clone())
        });
        if let Some(view) = saving {
            let wait = self.next_restart_wait;
            self.next_restart_wait = self.next_restart_wait.wrapping_add(1);
            self.pending_restart = Some(wait);
            view.update(cx, |view, cx| view.save_now(cx));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                this.update(cx, |this, cx| this.restart_save_timeout(wait, cx))
                    .ok();
            })
            .detach();
        } else {
            self.install_update(cx);
        }
    }

    /// Moves a restart on when the editor took too long to answer a save.
    fn restart_save_timeout(&mut self, wait: u64, cx: &mut Context<Self>) {
        if self.pending_restart == Some(wait) {
            self.pending_restart = None;
            self.install_update(cx);
        }
    }

    /// Puts the downloaded update in place, reopening the open file when there is one.
    fn install_update(&mut self, cx: &mut Context<Self>) {
        let Some(updates) = self.updates.clone() else {
            return;
        };
        let reopen = self
            .file
            .as_ref()
            .map(|open| open.view.read(cx).path().to_path_buf());
        updates.update(cx, |updates, cx| updates.install(reopen, cx));
    }

    /// Sends an ask that waited for the open file to save, with whatever is shown now.
    fn send_waiting_ask(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_ask.take() else {
            return;
        };
        if let Err(reason) = self.ask_store(&pending.words, cx) {
            cx.spawn(async move |this, cx| {
                this.update_in(cx, |this, window, cx| {
                    this.request = None;
                    this.request_words = None;
                    this.bar
                        .update(cx, |bar, cx| bar.set_failed(reason, window, cx));
                })
                .ok();
            })
            .detach();
        }
    }

    /// Sends an ask that waited for a save when the editor took too long to answer.
    fn ask_save_timeout(&mut self, wait: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self
            .pending_ask
            .as_ref()
            .filter(|pending| pending.wait == wait)
        else {
            return;
        };
        if pending.cloud {
            self.pending_ask = None;
            self.request = None;
            self.request_words = None;
            self.bar.update(cx, |bar, cx| {
                bar.restore(window, cx);
                bar.set_failed(
                    "Blank could not save the open file. Try again in a moment.",
                    window,
                    cx,
                );
            });
        } else {
            self.send_waiting_ask(cx);
        }
    }

    /// The file view, when a file is shown in the window.
    pub fn file(&self) -> Option<&Entity<FileView>> {
        self.file.as_ref().map(|open| &open.view)
    }

    /// Asks for a check for updates now, as `Check for updates` does.
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if let Some(updates) = self.updates.clone() {
            updates.update(cx, |updates, cx| updates.check_now(cx));
        }
    }

    fn settings_event(&mut self, event: &SettingsEvent, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        match event {
            SettingsEvent::Back => self.close_settings(cx),
            SettingsEvent::Upgrade => self.open_upgrade(cx),
            SettingsEvent::Cloud(action) => {
                if let Some(store) = self.store.clone() {
                    let action = action.clone();
                    store.update(cx, |store, cx| store.cloud_action(action, cx));
                }
            }
            SettingsEvent::MoveNow => {
                if let Some(store) = &self.store {
                    store.update(cx, |store, cx| store.start_move(cx));
                }
            }
            SettingsEvent::OpenCloud => {
                if let Some(store) = &self.store {
                    store.update(cx, |store, cx| store.open_paid_cloud(cx));
                }
            }
            SettingsEvent::CheckForUpdates => self.check_for_updates(cx),
            SettingsEvent::Restart => self.restart_into_update(cx),
            SettingsEvent::CheckAgain => {
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.look_again(cx));
                }
            }
            SettingsEvent::OpenSetupPage(address) => {
                if address.starts_with("https://") {
                    tracing::info!("opening the AI setup page");
                    cx.open_url(address);
                }
            }
            SettingsEvent::SetUp => {
                tracing::info!("asking to set the AI up");
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.set_up(cx));
                }
            }
            SettingsEvent::Code(code) => {
                if let Some(store) = self.store.clone() {
                    let code = code.clone();
                    store.update(cx, |store, cx| store.send_ai_code(code, cx));
                }
            }
            SettingsEvent::RetryPage => {
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.retry_setup_page(cx));
                }
            }
            SettingsEvent::Cancel => {
                tracing::info!("asking to stop setting the AI up");
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.stop_set_up(cx));
                }
            }
            SettingsEvent::SignOut => {
                tracing::info!("signing out from Settings");
                self.voice.update(cx, |voice, cx| voice.cancel(cx));
                if let Some(store) = self.store.clone() {
                    store.update(cx, |store, cx| store.sign_out(cx));
                }
            }
            SettingsEvent::WhatsApp => {
                self.open_in_whatsapp(crate::whatsapp::Place::Numbers, cx);
            }
            SettingsEvent::ConnectMail => self.open_mail(cx),
            SettingsEvent::DisconnectMail => {
                tracing::info!("disconnecting the mailbox from Settings");
                let asked = self
                    .store
                    .as_ref()
                    .and_then(|store| store.read(cx).mail_disconnect(cx));
                if let Some(asked) = asked {
                    cx.spawn(async move |this, cx| {
                        let result = asked.await;
                        this.update(cx, |this, cx| match result {
                            Ok(_) => {
                                tracing::info!("the mailbox was disconnected");
                                if let Some(store) = &this.store {
                                    store.update(cx, |store, cx| {
                                        store.mail_changed(Mailbox::None, cx)
                                    });
                                }
                            }
                            Err(_) => {
                                tracing::warn!("the mailbox could not be disconnected");
                            }
                        })
                        .ok();
                    })
                    .detach();
                } else {
                    tracing::warn!("the mailbox could not be disconnected");
                }
            }
            SettingsEvent::SetAi(choice) => {
                let asked = self.store.as_ref().and_then(|store| {
                    store.update(cx, |store, cx| store.set_ai(choice.clone(), cx))
                });
                let view = self.settings.get().map(|open| open.view.clone());
                match (asked, view) {
                    (Some(asked), Some(view)) => {
                        cx.spawn(async move |_this, cx| {
                            let result = asked.await;
                            view.update(cx, |view, cx| match result {
                                Ok(settings) => view.show_choices(settings, cx),
                                Err(_) => {
                                    tracing::warn!("the AI choice could not be saved");
                                    view.save_failed(cx);
                                }
                            });
                        })
                        .detach();
                    }
                    (_, Some(view)) => {
                        tracing::warn!("the AI choice could not be sent");
                        view.update(cx, |view, cx| view.save_failed(cx));
                    }
                    _ => {}
                }
            }
            SettingsEvent::OpenCopy => {
                let asked = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(paths))) = asked.await else {
                        return;
                    };
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    this.update(cx, |this, cx| {
                        this.request_copy_chosen(path, CopyOrigin::SettingsOpen, cx)
                    })
                    .ok();
                })
                .detach();
            }
            SettingsEvent::ConfirmCopy => {
                if let Some(path) = self.waiting_copy.take() {
                    let origin = self.copy_origin.take().unwrap_or(CopyOrigin::SettingsOpen);
                    self.begin_open_copy(path, origin, cx);
                }
            }
            SettingsEvent::CancelCopy => {
                self.waiting_copy = None;
                self.copy_origin = None;
                self.settings_problem = None;
                self.refresh_settings(cx);
                cx.notify();
            }
            SettingsEvent::ChooseLook(mode) => {
                let mode = *mode;
                blank_theme::Theme::blend_to(cx, mode);
                match crate::store::state_folder() {
                    Some(folder) => {
                        if let Err(error) = blank_theme::write_look(&folder, mode) {
                            tracing::warn!(reason = %error, "the look could not be saved");
                        }
                    }
                    None => tracing::warn!("the look could not be saved: no state folder"),
                }
            }
        }
    }

    fn open_settings_action(
        &mut self,
        _: &OpenSettings,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            cx.propagate();
            return;
        }
        let was_open = self.settings.is_open();
        self.top_bar_snap = true;
        self.open_settings(cx);
        if !was_open && self.settings.is_open() {
            self.settings.skip_next_appear();
        }
    }

    /// Command+O or the File menu asks the system for one file and shows it in this window.
    fn open_file_action(&mut self, _: &OpenFile, _window: &mut Window, cx: &mut Context<Self>) {
        if self.preview {
            cx.propagate();
            return;
        }
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| this.open_file_from_outside(&path, cx))
                .ok();
        })
        .detach();
    }

    /// The File menu or the bar asks for a new Excel file: asks where to put it.
    fn new_excel_file_action(
        &mut self,
        _: &NewExcelFile,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            cx.propagate();
            return;
        }
        self.ask_new_file(blank_editor_wire::FileKind::Sheet, cx);
    }

    /// The File menu or the bar asks for a new Word file: asks where to put it.
    fn new_word_file_action(
        &mut self,
        _: &NewWordFile,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            cx.propagate();
            return;
        }
        self.ask_new_file(blank_editor_wire::FileKind::Word, cx);
    }

    /// The File menu or the bar asks for a new PDF: asks where to put it.
    fn new_pdf_action(&mut self, _: &NewPdf, _window: &mut Window, cx: &mut Context<Self>) {
        if self.preview {
            cx.propagate();
            return;
        }
        self.ask_new_file(blank_editor_wire::FileKind::Pdf, cx);
    }

    /// A file dropped on the window: the first one Blank has an editor for is shown.
    fn files_dropped(
        &mut self,
        paths: &ExternalPaths,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview {
            cx.propagate();
            return;
        }
        let dropped = paths.paths();
        let chosen = dropped
            .iter()
            .find(|path| blank_editor_wire::FileKind::from_path(path).is_some())
            .or_else(|| dropped.first());
        if let Some(path) = chosen {
            self.open_file_from_outside(path, cx);
        }
    }

    /// Enter was pressed in the bar: sends what was typed with what the person is looking at.
    fn bar_event(&mut self, event: &BarEvent, window: &mut Window, cx: &mut Context<Self>) {
        let text = match event {
            BarEvent::Sent(text) => text,
            BarEvent::Review(row) => {
                let row = *row;
                self.bar.update(cx, |bar, cx| bar.dismiss(window, cx));
                self.reveal_today_row(row, cx);
                return;
            }
            BarEvent::Stopped => {
                self.dismiss(&Dismiss, window, cx);
                return;
            }
            BarEvent::StartSpeaking => {
                if !self.preview {
                    let hints = self.voice_hints(cx);
                    self.voice
                        .update(cx, |voice, cx| voice.start(window, hints, cx));
                    self.focus_bar_field(window, cx);
                }
                return;
            }
            BarEvent::StopSpeaking => {
                self.voice.update(cx, |voice, cx| voice.stop(cx));
                self.focus_bar_field(window, cx);
                return;
            }
            BarEvent::DiscardSpoken => {
                self.voice.update(cx, |voice, cx| voice.discard(cx));
                return;
            }
            BarEvent::TryAgain => {
                self.voice.update(cx, |voice, cx| voice.retry(cx));
                self.focus_bar_field(window, cx);
                return;
            }
            BarEvent::OpenMicrophoneSettings => {
                self.voice.update(cx, |voice, cx| voice.open_settings(cx));
                return;
            }
        };
        if text.trim().is_empty() {
            return;
        }
        if self.voice.read(cx).is_busy() {
            self.voice.update(cx, |voice, cx| voice.send_when_done(cx));
            return;
        }
        self.send_words(text, window, cx);
    }

    /// Sends the words in the bar to the AI, or shows why they could not be sent.
    fn send_words(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        if let Err(reason) = self.send_request(text, window, cx) {
            self.request = None;
            self.request_words = None;
            self.bar
                .update(cx, |bar, cx| bar.set_failed(reason, window, cx));
        }
    }

    /// Sends the add-column form's request the way the bar sends what a person typed. On a
    /// request taken the form closes; when it could not be sent the sentence shows in the
    /// form and the bar is left as it was.
    fn asked_for_column(&mut self, words: String, window: &mut Window, cx: &mut Context<Self>) {
        match self.send_request(&words, window, cx) {
            Ok(()) => self.list.update(cx, |list, cx| list.add_column_taken(cx)),
            Err(reason) => self
                .list
                .update(cx, |list, cx| list.add_column_failed(reason, cx)),
        }
    }

    /// Sends one request to the AI the way typing it in the bar does: with the context the
    /// person is looking at, the bar showing it working, and the window following the
    /// answer. Gives back the plain sentence when it could not be sent, and changes nothing
    /// on the bar then.
    fn send_request(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        tracing::info!(characters = text.chars().count(), "a request was sent");
        if self.voice.read(cx).is_busy() {
            self.voice.update(cx, |voice, cx| voice.cancel(cx));
        }
        if self.first_run_step(cx).is_some() {
            self.first_run_bar(text, window, cx);
            return Ok(());
        }
        if self.store.is_none() {
            return Err(NOT_CONNECTED.to_string());
        }
        let saving = self.file.as_ref().and_then(|open| {
            let view = open.view.read(cx);
            let cloud = view.row_file().is_some();
            (view.is_open() && (view.needs_save() || view.cloud_unsent()))
                .then(|| (open.view.clone(), cloud))
        });
        if let Some((view, cloud)) = saving {
            let wait = self.next_ask_wait;
            self.next_ask_wait = self.next_ask_wait.wrapping_add(1);
            self.pending_ask = Some(PendingAsk {
                words: text.to_string(),
                wait,
                cloud,
            });
            view.update(cx, |view, cx| view.save_now(cx));
            self.bar.update(cx, |bar, cx| {
                bar.set_text(text, cx);
                bar.set_working("Thinking", window, cx);
            });
            let seconds = if cloud { 10 } else { 3 };
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(seconds))
                    .await;
                this.update_in(cx, |this, window, cx| {
                    this.ask_save_timeout(wait, window, cx);
                })
                .ok();
            })
            .detach();
            return Ok(());
        }
        self.ask(text, window, cx)
    }

    /// Sends an ask at once, with what the person is looking at.
    fn ask(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.ask_store(text, cx)?;
        self.bar.update(cx, |bar, cx| {
            bar.set_text(text, cx);
            bar.set_working("Thinking", window, cx);
        });
        Ok(())
    }

    /// Sends an ask to the store with the context the person is looking at now.
    fn ask_store(&mut self, text: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let context = self.context_items(cx);
        let Some(store) = self.store.clone() else {
            return Err(NOT_CONNECTED.to_string());
        };
        let before = attention::asking_ids(store.read(cx).today());
        let spoken = self.bar.read(cx).has_spoken_words(cx);
        let sent = store.update(cx, |store, cx| {
            store.say(text.to_string(), context, spoken, cx)
        });
        match sent {
            Ok(request) => {
                self.request = Some(request);
                self.request_words = Some(text.to_string());
                self.asking_before = before;
                Ok(())
            }
            Err(reason) => Err(reason),
        }
    }

    /// Takes an ask typed in the Describe step's field: sends the description at once while
    /// the workspace is open, and holds it while the workspace is still opening.
    fn first_run_bar(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let open = store
            .as_ref()
            .is_some_and(|store| matches!(store.read(cx).phase(), Phase::Open));
        let spoken = self.bar.read(cx).has_spoken_words(cx);
        self.bar.update(cx, |bar, cx| bar.set_text("", cx));
        if open {
            if let Some(store) = store {
                let before = attention::asking_ids(store.read(cx).today());
                let sent = store.update(cx, |store, cx| {
                    store.say(text.to_string(), Vec::new(), spoken, cx)
                });
                match sent {
                    Ok(request) => {
                        self.request = Some(request);
                        self.request_words = Some(text.to_string());
                        self.asking_before = before;
                    }
                    Err(_) => {
                        tracing::warn!("a first-run description could not be sent");
                        self.held.push_back((text.to_string(), spoken));
                    }
                }
            } else {
                self.held.push_back((text.to_string(), spoken));
            }
        } else {
            self.held.push_back((text.to_string(), spoken));
            tracing::info!(
                held = self.held.len(),
                "held an ask typed during the first run"
            );
        }
        self.refresh_first_run(window, cx);
    }

    /// The names on screen that the speech engine listens for: the open record's title and
    /// the names of the rows in sight.
    fn voice_hints(&self, cx: &App) -> Vec<String> {
        let mut names = Vec::new();
        if let Some(open) = self.sheets.last()
            && let Some(title) = open.view.read(cx).title()
        {
            names.push(title.to_string());
        }
        match self.current_place() {
            Place::Today => names.extend(self.today.read(cx).names_in_sight()),
            Place::List(_) => names.extend(self.list.read(cx).names_in_sight()),
            Place::Scheduled | Place::Page(_) => {}
        }
        crate::voice::clean_hints(names)
    }

    /// What the person is looking at, as the request tells it to the AI.
    fn context_items(&self, cx: &App) -> Vec<ContextItem> {
        if let Some(open) = &self.file {
            let view = open.view.read(cx);
            if view.is_open() {
                if let Some((at, value)) = view.row_file() {
                    return vec![ContextItem::RowFile {
                        at: at.clone(),
                        value: value.to_string(),
                    }];
                }
                return vec![ContextItem::File {
                    path: view.path().to_string_lossy().into_owned(),
                }];
            }
        }
        let mut context = Vec::new();
        if let Some(open) = self.sheets.last() {
            context.push(ContextItem::Sheet {
                at: open.at.clone(),
            });
            return context;
        }
        match self.current_place() {
            Place::Today => {
                context.push(ContextItem::Today);
                if let Some(proposal) = self.today.read(cx).marked() {
                    context.push(ContextItem::TodayRow { proposal });
                }
            }
            Place::List(id) => {
                let row = self.list.read(cx).marked_row(&id);
                let scope = self.current_scope();
                context.push(ContextItem::List { list: id, scope });
                if let Some(row) = row {
                    context.push(row);
                }
            }
            Place::Scheduled => {}
            Place::Page(page) => {
                context.push(ContextItem::Page { page });
            }
        }
        context
    }

    /// Takes what the store says about the request this window sent for the AI.
    fn store_event(&mut self, event: &StoreEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // WhatsApp's own view hears this.
            StoreEvent::Changed | StoreEvent::WhatsApp(_) => {}
            StoreEvent::NotDone(words) => {
                self.show_toast(words.clone(), ToastTone::Bad, None, cx);
            }
            StoreEvent::FilesInDownloads { count } => {
                let count = *count;
                let words = if count == 1 {
                    "1 file could not be saved to Cloud. It is in Downloads.".to_string()
                } else {
                    format!("{count} files could not be saved to Cloud. They are in Downloads.")
                };
                cx.spawn(async move |this, cx| {
                    this.update(cx, |this, cx| {
                        this.show_toast(words, ToastTone::Bad, None, cx);
                    })
                    .ok();
                })
                .detach();
            }
            StoreEvent::CopyOpened { result } => {
                self.copy_opened(*result, cx);
            }
            StoreEvent::Refused { request, reason } => {
                if self.request.as_deref() != Some(request.as_str()) {
                    return;
                }
                self.request = None;
                self.request_words = None;
                let ready = self.first_run_step(cx) == Some(FirstRunStep::Ready);
                if ready {
                    tracing::warn!("a change asked for from the ready screen was refused");
                    self.ready_old_lines = None;
                    self.ready_lit.clear();
                    self.ready_answer = Some(ReadyAnswer::Failed(reason.clone()));
                } else if self.first_run_step(cx).is_some() {
                    tracing::warn!("a first-run request could not be sent");
                } else {
                    self.bar
                        .update(cx, |bar, cx| bar.set_failed(reason.clone(), window, cx));
                }
            }
            StoreEvent::Turn { request, turn } => {
                if self.request.as_deref() != Some(request.as_str()) {
                    return;
                }
                self.turn_change(turn, window, cx);
            }
            StoreEvent::Lost { request } => {
                if self.request.as_deref() != Some(request.as_str()) {
                    return;
                }
                self.end_file_work(cx);
                self.request = None;
                self.request_words = None;
                let ready = self.first_run_step(cx) == Some(FirstRunStep::Ready);
                if ready {
                    self.ready_old_lines = None;
                    self.ready_lit.clear();
                } else if self.first_run_step(cx).is_none() {
                    self.bar.update(cx, |bar, cx| bar.restore(window, cx));
                }
            }
        }
        self.refresh_first_run(window, cx);
    }

    /// Shows in the bar how the turn this window is following goes.
    fn turn_change(&mut self, turn: &Turn, window: &mut Window, cx: &mut Context<Self>) {
        if works_on_file(turn) {
            self.start_file_work(cx);
        }
        let step = self.first_run_step(cx);
        let first_run = step.is_some();
        // A build can be on Ready before its turn ends, so what was asked tells them apart.
        let ready_change = first_run && self.ready_old_lines.is_some();
        let build_step = !ready_change
            && (matches!(step, Some(FirstRunStep::Build | FirstRunStep::Ready))
                || self.shown_step == Some(FirstRunStep::Build));
        match turn.state {
            TurnState::Queued | TurnState::Running => {
                if !first_run {
                    let status = status_with_more(status_words(turn), self.held.len());
                    self.bar.update(cx, |bar, cx| bar.set_status(status, cx));
                }
            }
            TurnState::Completed => {
                self.end_file_work(cx);
                self.request = None;
                self.request_words = None;
                let before = std::mem::take(&mut self.asking_before);
                if first_run {
                    if build_step {
                        match self.store.clone() {
                            Some(store) if store.read(cx).is_busy() => {
                                self.pending_completion = Some(PendingCompletion {
                                    before,
                                    summary: String::new(),
                                    kind: CompletionKind::Build,
                                });
                                if self.completion_watch.is_none() {
                                    self.completion_watch = Some(cx.observe_in(
                                        &store,
                                        window,
                                        |this, store, window, cx| {
                                            if !store.read(cx).is_busy() {
                                                this.finish_completion(window, cx);
                                            }
                                        },
                                    ));
                                }
                            }
                            _ => self.finish_first_run_completion(before, window, cx),
                        }
                    } else if ready_change {
                        let summary = turn
                            .summary
                            .as_deref()
                            .map(reply_text)
                            .filter(|words| !words.is_empty())
                            .unwrap_or_else(|| "Done.".to_string());
                        self.ready_answer = Some(ReadyAnswer::Done(summary.clone()));
                        self.ready_said = true;
                        self.ready_lit.clear();
                        match self.store.clone() {
                            Some(store) if store.read(cx).is_busy() => {
                                self.pending_completion = Some(PendingCompletion {
                                    before: Vec::new(),
                                    summary,
                                    kind: CompletionKind::ReadyChange,
                                });
                                if self.completion_watch.is_none() {
                                    self.completion_watch = Some(cx.observe_in(
                                        &store,
                                        window,
                                        |this, store, window, cx| {
                                            if !store.read(cx).is_busy() {
                                                this.finish_completion(window, cx);
                                            }
                                        },
                                    ));
                                }
                            }
                            _ => self.finish_ready_change(window, cx),
                        }
                    }
                    return;
                }
                let summary = turn
                    .summary
                    .as_deref()
                    .map(reply_text)
                    .filter(|words| !words.is_empty())
                    .unwrap_or_else(|| "Done.".to_string());
                match self.store.clone() {
                    Some(store) if store.read(cx).is_busy() => {
                        self.pending_completion = Some(PendingCompletion {
                            before,
                            summary,
                            kind: CompletionKind::Turn,
                        });
                        if self.completion_watch.is_none() {
                            self.completion_watch =
                                Some(cx.observe_in(&store, window, |this, store, window, cx| {
                                    if !store.read(cx).is_busy() {
                                        this.finish_completion(window, cx);
                                    }
                                }));
                        }
                    }
                    _ => self.finish_turn_completion(before, summary, window, cx),
                }
            }
            TurnState::Stopped => {
                self.end_file_work(cx);
                self.request = None;
                self.request_words = None;
                self.asking_before.clear();
                if ready_change {
                    self.ready_old_lines = None;
                    self.ready_lit.clear();
                } else if !first_run {
                    self.bar.update(cx, |bar, cx| bar.restore(window, cx));
                }
            }
            TurnState::Failed => {
                self.end_file_work(cx);
                self.request = None;
                self.request_words = None;
                self.asking_before.clear();
                if ready_change {
                    self.ready_old_lines = None;
                    self.ready_lit.clear();
                    self.ready_answer = Some(ReadyAnswer::Failed(failure_sentence(turn)));
                } else if !first_run {
                    let summary = failure_sentence(turn);
                    self.bar
                        .update(cx, |bar, cx| bar.set_failed(summary, window, cx));
                    self.notify_if_away(attention::FAILED_BODY.to_string(), window, cx);
                } else if build_step {
                    self.notify_if_away(attention::FAILED_BODY.to_string(), window, cx);
                }
            }
        }
    }

    /// Counts what the completed turn prepared once the store has finished reading, and
    /// shows its reply or, during the first run's Build step, only notifies the computer.
    fn finish_completion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_completion.take() else {
            return;
        };
        match pending.kind {
            CompletionKind::Build => {
                self.finish_first_run_completion(pending.before, window, cx);
            }
            CompletionKind::ReadyChange => {
                self.finish_ready_change(window, cx);
            }
            CompletionKind::Turn => {
                self.finish_turn_completion(pending.before, pending.summary, window, cx);
            }
        }
    }

    /// Lights the Ready screen's rows that a completed change brought that were not there
    /// before, once the store has finished reading.
    fn finish_ready_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let today = self
            .store
            .as_ref()
            .map(|store| store.read(cx).today().to_vec())
            .unwrap_or_default();
        let old = self.ready_old_lines.take().unwrap_or_default();
        self.ready_lit = waiting_lines(&today)
            .into_iter()
            .enumerate()
            .filter(|(_, words)| !old.contains(words))
            .map(|(index, _)| index)
            .collect();
        self.refresh_first_run(window, cx);
    }

    /// Tells the computer about a turn that completed during the first run's Build step,
    /// with the same fixed words as any other turn.
    fn finish_first_run_completion(
        &mut self,
        before: Vec<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let today = self
            .store
            .as_ref()
            .map(|store| store.read(cx).today().to_vec())
            .unwrap_or_default();
        let count = attention::prepared_ids(&before, &today).len();
        self.notify_if_away(attention::completed_body(count), window, cx);
    }

    /// Shows the reply of a completed turn, with `Review` when it prepared rows.
    fn finish_turn_completion(
        &mut self,
        before: Vec<i64>,
        summary: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let today = self
            .store
            .as_ref()
            .map(|store| store.read(cx).today().to_vec())
            .unwrap_or_default();
        let prepared = attention::prepared_ids(&before, &today);
        let count = prepared.len();
        let newest = prepared.into_iter().max();
        self.bar.update(cx, |bar, cx| {
            bar.set_done(summary, window, cx);
            if let Some(row) = newest {
                bar.set_review(Some(row), cx);
            }
        });
        if count > 0
            && !self.showing_today()
            && let Some(row) = newest
        {
            self.show_toast(
                attention::waiting_words(count),
                ToastTone::Plain,
                Some(attention::ToastAction::Show(row)),
                cx,
            );
        }
        self.notify_if_away(attention::completed_body(count), window, cx);
    }

    /// Posts a notification to the computer when the window is not the active one.
    fn notify_if_away(&self, body: String, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() {
            cx.show_system_notification(SystemNotification {
                tag: attention::NOTIFICATION_TAG.into(),
                title: attention::NOTIFICATION_TITLE.into(),
                body: body.into(),
                actions: Vec::new(),
            });
        }
    }

    /// Whether the window is showing Today with nothing open over it.
    fn showing_today(&self) -> bool {
        self.current_place() == Place::Today
            && self.sheets.is_empty()
            && !self.settings.is_open()
            && !self.mail.is_open()
            && !self.whatsapp.is_open()
            && self.file.is_none()
    }

    /// Goes to Today and marks the row with `row`, scrolled into view.
    fn reveal_today_row(&mut self, row: i64, cx: &mut Context<Self>) {
        self.go_to(Place::Today, cx);
        self.today.update(cx, |today, cx| today.mark(row, cx));
    }

    /// The name of the open place, as its title shows it.
    fn place_title(&self) -> String {
        match self.current_place() {
            Place::List(id) => self
                .workspace
                .lists
                .iter()
                .find(|list| list.id == id)
                .map(|list| list.name.clone())
                .unwrap_or_else(|| "Today".to_string()),
            Place::Page(id) => self
                .workspace
                .pages
                .iter()
                .find(|page| page.id == id)
                .map(|page| page.name.clone())
                .unwrap_or_else(|| "Today".to_string()),
            Place::Today => "Today".to_string(),
            Place::Scheduled => "Scheduled".to_string(),
        }
    }

    /// The one line of context beside the open view's title: the day on Today, and in a
    /// list what the workspace says about it, or about the process that is shown.
    pub fn aside(&self) -> Option<String> {
        match self.current_place() {
            Place::Today => self.workspace.day.clone(),
            Place::Scheduled | Place::Page(_) => None,
            Place::List(id) => {
                // The filter row shows the count at its right when it is on, so the header
                // does not say it a second time.
                let filter_row_on = self
                    .chosen_finds
                    .borrow()
                    .get(&id)
                    .is_some_and(|choices| choices.filters_open || !choices.filters.is_empty());
                if !filter_row_on
                    && self
                        .chosen_finds
                        .borrow()
                        .get(&id)
                        .is_some_and(ListChoices::is_finding)
                    && let Some(matching) = self.list_matching.get()
                {
                    let list = self.workspace.lists.iter().find(|list| list.id == id)?;
                    let total = match self.current_scope() {
                        Some(chosen) => list
                            .scopes
                            .iter()
                            .find(|scope| scope.name == chosen)
                            .map(|scope| scope.count),
                        None => list.count,
                    };
                    return Some(matching_words(matching, total));
                }
                let list = self.workspace.lists.iter().find(|list| list.id == id)?;
                match self.current_scope() {
                    Some(chosen) => list
                        .scopes
                        .iter()
                        .find(|scope| scope.name == chosen)
                        .and_then(|scope| scope.aside.clone()),
                    None => list.aside.clone(),
                }
            }
        }
    }

    /// Makes the next screen that appears stand at rest.
    fn screen_still(&mut self) {
        self.screen_side = Side::None;
        self.screen_distance = 0.0;
        self.screen_duration = QUICK;
        self.screen_skip = true;
    }

    /// Makes the next screen that appears fade in place.
    fn screen_fade(&mut self, duration: Duration) {
        self.screen_side = Side::None;
        self.screen_distance = 0.0;
        self.screen_duration = duration;
        self.screen_skip = false;
    }

    /// Makes the next screen that appears fade and slide in from `side`.
    fn screen_from(&mut self, side: Side, distance: f32, duration: Duration) {
        self.screen_side = side;
        self.screen_distance = distance;
        self.screen_duration = duration;
        self.screen_skip = false;
    }

    /// Keeps the pane under an overlay at rest when the overlay goes away.
    fn skip_hidden_pane(&mut self) {
        if self.sheets.last().is_some_and(|open| open.from_list)
            && matches!(self.current_place(), Place::List(_))
            && self.viewport_width >= 1000.0
        {
            self.pane_leave.skip_next_appear();
        }
    }

    /// Opens Today, one of the pages or one of the lists at rest.
    pub fn go_to(&mut self, place: Place, cx: &mut Context<Self>) {
        self.screen_still();
        self.top_bar_snap = true;
        self.go_to_place(place, cx);
    }

    /// Moves to a section clicked in the top bar, sliding its screen in from the side
    /// it sits on.
    fn go_to_tab(&mut self, place: Place, cx: &mut Context<Self>) {
        let from = self.section_order(&self.current_place());
        let to = self.section_order(&place);
        if to > from {
            self.screen_from(Side::Right, 12.0, OPEN);
        } else if to < from {
            self.screen_from(Side::Left, 12.0, OPEN);
        } else {
            self.screen_fade(QUICK);
        }
        self.go_to_place(place, cx);
    }

    /// Where a section stands in the row at the top: Today first, then the pages and
    /// the lists.
    fn section_order(&self, place: &Place) -> usize {
        let pages = self.workspace.pages.len();
        match place {
            Place::Today => 0,
            Place::Scheduled => pages + self.workspace.lists.len() + 1,
            Place::Page(id) => self
                .workspace
                .pages
                .iter()
                .position(|page| &page.id == id)
                .map(|index| index + 1)
                .unwrap_or(1),
            Place::List(id) => {
                pages
                    + self
                        .workspace
                        .lists
                        .iter()
                        .position(|list| &list.id == id)
                        .map(|index| index + 1)
                        .unwrap_or(1)
            }
        }
    }

    /// Opens Today, one of the pages or one of the lists.
    fn go_to_place(&mut self, place: Place, cx: &mut Context<Self>) {
        self.close_covers(cx);
        self.close_file(cx);
        self.sheets.clear();
        if self.pane_leave.is_open() {
            self.pane_leave.close(cx);
        }
        self.pane_leaving = false;
        self.pane_opening = false;
        self.list
            .update(cx, |list, cx| list.set_picked_row(None, cx));
        if self.place != place {
            self.list.update(cx, |list, cx| list.clear(cx));
            self.page.update(cx, |page, cx| page.clear(cx));
        }
        self.place = place;
        self.load_list(cx);
        self.load_page(cx);
        cx.notify();
    }

    /// Reads the open list again, as far down as it has been read. Does nothing on Today
    /// or without a workspace.
    fn load_list(&mut self, cx: &mut Context<Self>) {
        self.list_load = None;
        if self.list_notices.is_none() {
            self.list_notices = Some(cx.subscribe(
                &self.list,
                |this, _, event: &ListNotice, cx| match event {
                    ListNotice::Opened(open) => this.open_page_target(open.clone(), cx),
                    ListNotice::FindChanged { clear_selection } => {
                        let clear_selection = *clear_selection;
                        this.list
                            .update(cx, |list, cx| list.restart(clear_selection, cx));
                        this.load_list(cx);
                        cx.notify();
                    }
                    ListNotice::PageChanged => {
                        this.load_list(cx);
                        cx.notify();
                    }
                    ListNotice::ViewChanged => cx.notify(),
                },
            ));
        }
        let Place::List(id) = self.current_place() else {
            return;
        };
        let window_focus = self.focus_handle.clone();
        self.list.update(cx, |list, cx| {
            list.set_list(id.clone(), cx);
            list.set_window_focus(window_focus);
        });
        let scope = self.current_scope();
        self.list
            .update(cx, |list, cx| list.set_scope(scope.clone(), cx));
        let tiles = self
            .workspace
            .lists
            .iter()
            .find(|list| list.id == id)
            .map(|list| match scope.as_deref() {
                Some(chosen) => list
                    .scopes
                    .iter()
                    .find(|scope| scope.name == chosen)
                    .map(|scope| scope.tiles.clone())
                    .unwrap_or_default(),
                None => list.tiles.clone(),
            })
            .unwrap_or_default();
        self.list.update(cx, |list, cx| list.set_tiles(tiles, cx));
        let Some(store) = self.store.clone() else {
            return;
        };
        self.list
            .update(cx, |list, cx| list.set_store(store.clone(), cx));
        let (page_no, per_page, page_size_known) = self.list.read(cx).page_request();
        let query = self
            .chosen_finds
            .borrow()
            .get(&id)
            .map(|choices| choices.query())
            .unwrap_or_default();
        let search = query.search.clone();
        let filters = query.filters.clone();
        let limit = if page_size_known { per_page } else { 0 };
        let offset = if page_size_known {
            page_no.saturating_sub(1).saturating_mul(per_page as usize)
        } else {
            0
        };
        let offset = u32::try_from(offset).unwrap_or(u32::MAX);
        let probe = !page_size_known;
        let Some(read) = store
            .read(cx)
            .list_find(&id, scope.as_deref(), limit, offset, query, cx)
        else {
            return;
        };
        let store_for_board = store.clone();
        self.list_load = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            let mut board_read = None;
            this.update(cx, |this: &mut BlankWindow, cx| {
                if this.place != Place::List(id.clone()) {
                    return;
                }
                let page = match result {
                    Ok(page) => page,
                    Err(error) => {
                        this.list_load = None;
                        this.list
                            .update(cx, |list, cx| list.fail(format!("{error:#}"), cx));
                        cx.notify();
                        return;
                    }
                };
                let actual_size = page.look.per_page;
                if probe || actual_size != per_page {
                    this.list
                        .update(cx, |list, _cx| list.learn_page_size(actual_size));
                    this.load_list(cx);
                    cx.notify();
                    return;
                }
                let target = this.list.read(cx).page_request().0;
                if let Some(total) = page.matching {
                    let last = page_count(total, actual_size);
                    if target > last {
                        this.list.update(cx, |list, _cx| list.clamp_page(last));
                        this.load_list(cx);
                        cx.notify();
                        return;
                    }
                }
                let board_declared = page.views.board.is_some();
                let mut board_showing = Vec::new();
                let mut board_include = Vec::new();
                this.list.update(cx, |list, cx| {
                    list.set_list(id.clone(), cx);
                    list.show(page, cx);
                    board_showing = list.board_showing();
                    board_include = list.board_include();
                });
                if board_declared {
                    let board_scope = if this.list.read(cx).board_by_scope() {
                        None
                    } else {
                        scope.clone()
                    };
                    board_read = store_for_board.read(cx).board(
                        &id,
                        board_scope.as_deref(),
                        search.as_deref(),
                        filters,
                        board_showing,
                        board_include,
                        cx,
                    );
                }
                if board_read.is_none() {
                    this.list_load = None;
                }
                cx.notify();
            })
            .ok();
            let Some(asked) = board_read else {
                return;
            };
            let answer = asked.await;
            this.update(cx, |this: &mut BlankWindow, cx| {
                if this.place != Place::List(id.clone()) {
                    return;
                }
                this.list_load = None;
                this.list.update(cx, |list, cx| match answer {
                    Ok(board) => list.show_board(board, cx),
                    Err(error) => list.fail_board(format!("{error:#}"), cx),
                });
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads the open page again. Does nothing when the window is not on a page or has no
    /// workspace. A read under way for the same page finishes and is shown; a notice that
    /// came meanwhile makes the page be read once more after it, and no more than once.
    fn load_page(&mut self, cx: &mut Context<Self>) {
        let Place::Page(id) = self.current_place() else {
            self.page_load = None;
            self.page_reading = None;
            self.page_reread = false;
            return;
        };
        if self.page_reading.as_deref() == Some(id.as_str()) && self.page_load.is_some() {
            self.page_reread = true;
            return;
        }
        self.start_page_read(id, cx);
    }

    /// Starts reading the page `id`, letting the answer be shown on the page view.
    fn start_page_read(&mut self, id: String, cx: &mut Context<Self>) {
        self.page_load = None;
        self.page_reread = false;
        let Some(store) = self.store.as_ref() else {
            self.page_reading = None;
            return;
        };
        let Some(read) = store.read(cx).page(&id, cx) else {
            self.page_reading = None;
            return;
        };
        self.page_reading = Some(id.clone());
        self.page_load = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this: &mut BlankWindow, cx| {
                if this.page_reading.as_deref() != Some(id.as_str()) {
                    return;
                }
                this.page_load = None;
                if this.current_place() != Place::Page(id.clone()) {
                    this.page_reading = None;
                    return;
                }
                let today = this
                    .store
                    .as_ref()
                    .and_then(|store| store.read(cx).date().map(str::to_string));
                this.page.update(cx, |page, cx| match result {
                    Ok(Some(found)) => page.show_on_day(found, today.as_deref(), cx),
                    Ok(None) => page.miss(cx),
                    Err(_) => {
                        tracing::warn!(page = %id, "a page could not be read");
                        page.fail(cx);
                    }
                });
                if this.page_reread && this.current_place() == Place::Page(id.clone()) {
                    this.start_page_read(id, cx);
                } else {
                    this.page_reading = None;
                }
            })
            .ok();
        }));
    }

    /// Runs an action a page offers, with the page as its origin and no key.
    fn run_page_action(&mut self, index: usize, act: String, cx: &mut Context<Self>) {
        let Place::Page(page) = self.current_place() else {
            self.page
                .update(cx, |page, cx| page.finish_action(index, cx));
            return;
        };
        let Some(store) = self.store.clone() else {
            self.page
                .update(cx, |page, cx| page.finish_action(index, cx));
            return;
        };
        let input = Json::Object(JsonMap::new());
        let origin = Origin::Page { page: page.clone() };
        let asked = store.read(cx).act(origin, &act, input, cx);
        match asked {
            Some(asked) => {
                cx.spawn(async move |this, cx| {
                    let result = asked.await;
                    this.update(cx, |this, cx| {
                        this.page
                            .update(cx, |page, cx| page.finish_action(index, cx));
                        match result {
                            Ok(Changed {
                                done: true,
                                change,
                                said,
                                ..
                            }) => {
                                tracing::info!(page = %page, "an action on a page was done");
                                let mut words = said
                                    .filter(|words| !words.trim().is_empty())
                                    .unwrap_or_else(|| "Done.".to_string());
                                if !words.ends_with(['.', '!', '?']) {
                                    words.push('.');
                                }
                                this.told(words, ToastTone::Good, change, cx);
                            }
                            Ok(Changed {
                                done: false,
                                refusal,
                                ..
                            }) => {
                                tracing::info!(page = %page, "an action on a page was refused");
                                let words = refusal
                                    .filter(|words| !words.trim().is_empty())
                                    .unwrap_or_else(|| {
                                        "This could not be done, and nothing was changed."
                                            .to_string()
                                    });
                                this.show_toast(words, ToastTone::Bad, None, cx);
                            }
                            Err(_) => {
                                tracing::warn!(
                                    page = %page,
                                    "an action on a page did not go through"
                                );
                                this.show_toast(
                                    "Blank could not do this. Nothing was changed.",
                                    ToastTone::Bad,
                                    None,
                                    cx,
                                );
                            }
                        }
                    })
                    .ok();
                })
                .detach();
            }
            None => {
                tracing::warn!(page = %page, "an action on a page could not be sent");
                self.page
                    .update(cx, |page, cx| page.finish_action(index, cx));
                self.show_toast(
                    "Blank could not do this. Nothing was changed.",
                    ToastTone::Bad,
                    None,
                    cx,
                );
            }
        }
    }

    /// Moves a card on a page's board as one hand change that sets the board's column.
    fn move_card(
        &mut self,
        card: &BoardCard,
        table: String,
        column: String,
        value: String,
        column_name: String,
        cx: &mut Context<Self>,
    ) {
        let Place::Page(page) = self.current_place() else {
            return;
        };
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(Json::Object(key)) = card.row.clone() else {
            return;
        };
        let mut set = JsonMap::new();
        set.insert(column.clone(), Json::String(value.clone()));
        let mut change = JsonMap::new();
        change.insert("op".to_string(), Json::String("update".to_string()));
        change.insert("table".to_string(), Json::String(table.clone()));
        change.insert("key".to_string(), Json::Object(key));
        change.insert("set".to_string(), Json::Object(set));
        let changes = vec![Json::Object(change)];
        let origin = Origin::Page { page: page.clone() };
        let asked = store.read(cx).change(origin, changes, cx);
        match asked {
            Some(asked) => {
                cx.spawn(async move |this, cx| {
                    let result = asked.await;
                    this.update(cx, |this, cx| match result {
                        Ok(Changed {
                            done: true, change, ..
                        }) => {
                            tracing::info!(
                                page = %page,
                                table = %table,
                                column = %column,
                                "a card was moved on a page"
                            );
                            let words = format!("Moved to {column_name}.");
                            this.told(words, ToastTone::Good, change, cx);
                        }
                        Ok(Changed {
                            done: false,
                            refusal,
                            ..
                        }) => {
                            tracing::info!(
                                page = %page,
                                table = %table,
                                column = %column,
                                "a card move on a page was refused"
                            );
                            let words = refusal
                                .filter(|words| !words.trim().is_empty())
                                .unwrap_or_else(|| "That cannot be changed by hand.".to_string());
                            this.show_toast(words, ToastTone::Bad, None, cx);
                        }
                        Err(_) => {
                            tracing::warn!(
                                page = %page,
                                table = %table,
                                column = %column,
                                "a card move on a page did not go through"
                            );
                            this.show_toast(
                                "Blank could not save this. Nothing was changed.",
                                ToastTone::Bad,
                                None,
                                cx,
                            );
                        }
                    })
                    .ok();
                })
                .detach();
            }
            None => {
                tracing::warn!(
                    page = %page,
                    table = %table,
                    column = %column,
                    "a card move on a page could not be sent"
                );
                self.show_toast(
                    "Blank could not save this. Nothing was changed.",
                    ToastTone::Bad,
                    None,
                    cx,
                );
            }
        }
    }

    /// Opens what a block on a page points to: a list, perhaps one of its processes, or a
    /// thing's sheet over the page.
    pub fn open_page_target(&mut self, open: Open, cx: &mut Context<Self>) {
        match open {
            Open::List {
                list,
                scope,
                filters,
            } => {
                let known = scope.as_ref().is_some_and(|name| {
                    self.workspace
                        .lists
                        .iter()
                        .find(|known| known.id == list)
                        .is_some_and(|known| {
                            known.scopes.len() > 1
                                && known.scopes.iter().any(|scope| &scope.name == name)
                        })
                });
                if known {
                    if let Some(scope) = scope {
                        self.chosen_scopes.insert(list.clone(), scope);
                    }
                } else {
                    self.chosen_scopes.remove(&list);
                }
                let filters_set = !filters.is_empty();
                if filters_set {
                    let mut book = self.chosen_finds.borrow_mut();
                    let choices = book.entry(list.clone()).or_default();
                    choices.search.clear();
                    choices.filters = filters;
                }
                self.go_to(Place::List(list.clone()), cx);
                if filters_set {
                    self.list.update(cx, |list, cx| {
                        list.sync_choices_from_outside(cx);
                    });
                }
            }
            Open::Sheet { sheet, key } => {
                self.open_sheet(SheetRef { kind: sheet, key }, cx);
            }
        }
    }

    /// The process chosen in the open list. `None` on Today, when the whole list is
    /// shown, or when the list no longer has that process.
    fn current_scope(&self) -> Option<String> {
        let Place::List(id) = self.current_place() else {
            return None;
        };
        let chosen = self.chosen_scopes.get(&id)?;
        let list = self.workspace.lists.iter().find(|list| list.id == id)?;
        (list.scopes.len() > 1 && list.scopes.iter().any(|scope| &scope.name == chosen))
            .then(|| chosen.clone())
    }

    /// Shows one process of the open list, or with `None` all of it.
    pub fn choose_scope(&mut self, scope: Option<String>, cx: &mut Context<Self>) {
        let Place::List(id) = self.current_place() else {
            return;
        };
        if self.current_scope() == scope {
            return;
        }
        match scope {
            Some(scope) => {
                self.chosen_scopes.insert(id, scope);
            }
            None => {
                self.chosen_scopes.remove(&id);
            }
        }
        self.list.update(cx, |list, cx| list.to_top(cx));
        self.load_list(cx);
        cx.notify();
    }

    /// Cmd+F puts the keyboard in the open list's search field and selects its text.
    fn focus_list_search(
        &mut self,
        _: &FocusListSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.is_open()
            || self.moving.is_some()
            || self.mail.is_open()
            || self.whatsapp.is_open()
            || self.sheet_takes_whole_view(window)
        {
            return;
        }
        if !matches!(self.current_place(), Place::List(_)) {
            return;
        }
        self.list
            .update(cx, |list, cx| list.focus_search(window, cx));
    }

    /// Whether the open list is still being read.
    pub fn is_reading_list(&self) -> bool {
        self.list_load.is_some()
    }

    /// Opens a thing's sheet on top of what the window shows.
    pub fn open_sheet(&mut self, at: SheetRef, cx: &mut Context<Self>) {
        if self.sheets.last().is_some_and(|open| open.at == at) {
            return;
        }
        self.push_sheet(at, false, cx);
    }

    /// Opens the record of a list's row. In a wide window it shows in a pane beside the
    /// list, replacing a record already open there.
    pub fn open_list_row(&mut self, at: SheetRef, cx: &mut Context<Self>) {
        let mut replacing = false;
        if let Some(open) = self.sheets.last()
            && open.from_list
        {
            if open.at == at {
                return;
            }
            self.sheets.pop();
            replacing = true;
        }
        self.pane_opening = !replacing;
        self.push_sheet(at, true, cx);
    }

    /// Opens a thing's sheet on top of what the window shows. `from_list` says it was
    /// opened from a row of a list.
    fn push_sheet(&mut self, at: SheetRef, from_list: bool, cx: &mut Context<Self>) {
        self.screen_from(Side::Right, 20.0, OPEN);
        let back = self.back_title(cx);
        let view = cx.new(|cx| SheetView::new(back, cx));
        if from_list {
            view.update(cx, |view, _| view.set_from_list());
        }
        let store = self.store.clone();
        let whatsapp = crate::whatsapp::Frame::of(&self.whatsapp.view, cx);
        view.update(cx, |view, cx| {
            view.hand_over(at.clone(), store, whatsapp, cx);
        });
        let events = cx.subscribe(&view, |this, _, event: &SheetEvent, cx| match event {
            SheetEvent::Back => this.back(cx),
            SheetEvent::Opened(at) => this.open_sheet(at.clone(), cx),
            SheetEvent::Told { words, tone, undo } => this.told(words.clone(), *tone, *undo, cx),
            SheetEvent::OpenAddress { kind, value } => this.open_address(*kind, value, cx),
            SheetEvent::OpenFile { path } => this.open_file(path, cx),
            SheetEvent::OpenRowFile { at, value } => this.show_cloud_file(at, value, cx),
            SheetEvent::WhatsApp(whom) => this.write_on_whatsapp(whom, cx),
            SheetEvent::WriteEmail(draft) => this.compose_mail(draft.clone(), cx),
            SheetEvent::OpenThread { thread, folder } => {
                this.open_thread_in_mail(*thread, *folder, cx);
            }
        });
        if from_list {
            self.pane_leave.show(view.clone());
        }
        self.sheets.push(OpenSheet {
            at,
            view,
            from_list,
            load: None,
            _events: events,
        });
        self.load_sheet(cx);
        cx.notify();
    }

    /// Reads the sheet on top again. Does nothing without one, or without a workspace.
    fn load_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.sheets.last_mut() else {
            return;
        };
        open.load = None;
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let Some(read) = store.read(cx).sheet(&open.at, cx) else {
            return;
        };
        let view = open.view.entity_id();
        let at = open.at.clone();
        let store = store.clone();
        open.load = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this: &mut BlankWindow, cx| {
                // The sheet may have been closed while this was read.
                let Some(open) = this
                    .sheets
                    .iter_mut()
                    .find(|open| open.view.entity_id() == view)
                else {
                    return;
                };
                open.load = None;
                open.view.update(cx, |sheet, cx| match result {
                    Ok(Some(found)) => {
                        let row = found.row.clone();
                        sheet.show(found, cx);
                        crate::history::load(cx, &at, row.as_ref(), store.clone());
                    }
                    Ok(None) => {
                        sheet.miss(cx);
                        crate::history::clear(cx);
                    }
                    Err(error) => {
                        sheet.fail(format!("{error:#}"), cx);
                        crate::history::clear(cx);
                    }
                });
            })
            .ok();
        }));
    }

    /// Closes the sheet on top and shows what was under it. Does nothing without one.
    pub fn back(&mut self, cx: &mut Context<Self>) {
        let popped = self.sheets.last().map(|open| open.from_list);
        let Some(from_list) = popped else {
            return;
        };
        self.sheets.pop();
        let wide_list =
            matches!(self.current_place(), Place::List(_)) && self.viewport_width >= 1000.0;
        let pane_closed = from_list && wide_list;
        if pane_closed {
            self.pane_leave.close(cx);
            self.pane_leaving = true;
            self.refocus_window = true;
        } else {
            self.screen_from(Side::Left, 20.0, OPEN);
            if from_list {
                self.pane_leave.close(cx);
            }
            self.pane_leaving = false;
        }
        if wide_list {
            self.skip_hidden_pane();
        }
        if !self.sheets.last().is_some_and(|open| open.from_list) {
            self.list
                .update(cx, |list, cx| list.set_picked_row(None, cx));
        }
        // What is now on top may have changed while it was covered.
        self.load_sheet(cx);
        cx.notify();
    }

    /// Takes a line a change wants shown, shows it as a toast, and remembers the change it
    /// can take back.
    fn told(&mut self, words: String, tone: ToastTone, undo: Option<i64>, cx: &mut Context<Self>) {
        if let Some(id) = undo {
            self.last_hand_change = Some(id);
            tracing::info!(change = self.last_hand_change, "a hand change was saved");
        }
        let action = undo.map(attention::ToastAction::Undo);
        self.show_toast(words, tone, action, cx);
    }

    /// The last toast this window showed, as the live pictures read what happened.
    pub fn last_toast(&self) -> Option<&ShownTell> {
        self.shown_tells.last()
    }

    /// Takes the last hand change this window was told about back.
    fn undo_hand_change(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.last_hand_change.take() else {
            return;
        };
        self.undo_change(id, cx);
    }

    /// Opens a mail, call or web address a sheet asked to open, after checking it.
    fn open_address(&mut self, kind: FieldKind, value: &str, cx: &mut Context<Self>) {
        if let Some(address) = crate::sheet_edit::open_address(kind, value) {
            tracing::info!(kind = ?kind, "opening an address from a sheet");
            cx.open_url(&address);
        }
    }

    /// Opens a file a sheet asked to open in Blank's own editor view.
    fn open_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        self.show_file(path, cx);
    }

    /// Cmd+Z takes the last hand change back, unless a text field is being edited.
    fn undo_hand_change_action(
        &mut self,
        _: &UndoHandChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bar.read(cx).has_keyboard(window, cx) {
            return;
        }
        if self
            .sheet()
            .is_some_and(|sheet| sheet.read(cx).has_text_keyboard(window, cx))
            || Self::text_field_has_keys(window)
        {
            return;
        }
        self.undo_hand_change(cx);
    }

    /// Moves the keyboard to the next tab stop.
    fn focus_next(&mut self, _: &FocusNext, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_next(cx);
    }

    /// Moves the keyboard to the previous tab stop.
    fn focus_prev(&mut self, _: &FocusPrev, window: &mut Window, cx: &mut Context<Self>) {
        window.focus_prev(cx);
    }

    /// The sheet on top, when one is open.
    pub fn sheet(&self) -> Option<&Entity<SheetView>> {
        self.sheets.last().map(|open| &open.view)
    }

    /// The Settings view, when Settings is open.
    pub fn settings(&self) -> Option<&Entity<SettingsView>> {
        self.settings.get().map(|open| &open.view)
    }

    /// Whether the sheet on top is still being read.
    pub fn is_reading_sheet(&self) -> bool {
        self.sheets.last().is_some_and(|open| open.load.is_some())
    }

    fn today_event(&mut self, event: &TodayEvent, cx: &mut Context<Self>) {
        match event {
            TodayEvent::Opened(at) => self.open_sheet(at.clone(), cx),
            TodayEvent::OpenEmail(thread) => self.open_mail_to(*thread, cx),
            TodayEvent::Step(step) => self.open_persons_step(step, cx),
            TodayEvent::Approved(id) => {
                let Some(store) = self.store.clone() else {
                    return;
                };
                let id = *id;
                store.update(cx, |store, cx| store.approve(id, cx));
            }
            TodayEvent::Undone(id) => {
                let Some(store) = self.store.clone() else {
                    return;
                };
                let id = *id;
                store.update(cx, |store, cx| store.undo(id, cx));
            }
            TodayEvent::Deleted(id) => {
                let Some(store) = self.store.clone() else {
                    self.show_toast(
                        "Blank could not delete this. Nothing was changed.",
                        ToastTone::Bad,
                        None,
                        cx,
                    );
                    return;
                };
                let id = *id;
                let asked = store.update(cx, |store, cx| store.withdraw(id, cx));
                let Some(asked) = asked else {
                    self.show_toast(
                        "Blank could not delete this. Nothing was changed.",
                        ToastTone::Bad,
                        None,
                        cx,
                    );
                    return;
                };
                cx.spawn(async move |this, cx| {
                    let result = asked.await;
                    this.update(cx, |this, cx| match result {
                        Ok(decided) if decided.done => {
                            tracing::info!(id, "a row was taken off Today");
                            this.show_toast(attention::DELETED, ToastTone::Good, None, cx);
                        }
                        Ok(decided) => {
                            tracing::info!(id, "the workspace refused to take a row off Today");
                            let words = decided
                                .refusal
                                .filter(|words| !words.trim().is_empty())
                                .unwrap_or_else(|| {
                                    "This could not be deleted. Nothing was changed.".to_string()
                                });
                            this.show_toast(words, ToastTone::Bad, None, cx);
                        }
                        Err(_) => {
                            tracing::warn!(id, "a row on Today could not be deleted");
                            this.show_toast(
                                "Blank could not delete this. Nothing was changed.",
                                ToastTone::Bad,
                                None,
                                cx,
                            );
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    fn current_place(&self) -> Place {
        match &self.place {
            Place::List(id) if self.workspace.lists.iter().any(|list| &list.id == id) => {
                self.place.clone()
            }
            Place::Page(id) if self.workspace.pages.iter().any(|page| &page.id == id) => {
                self.place.clone()
            }
            Place::Scheduled => Place::Scheduled,
            _ => Place::Today,
        }
    }

    fn close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview {
            cx.propagate();
            return;
        }
        self.voice.update(cx, |voice, cx| voice.cancel(cx));
        window.remove_window();
    }

    /// Stops the request this window is following, as Escape does.
    fn stop_request(&mut self, cx: &mut Context<Self>) {
        if let (Some(request), Some(store)) = (self.request.clone(), self.store.clone()) {
            store.update(cx, |store, cx| store.stop(&request, cx));
        }
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.sign_in_screen(cx).is_some() {
            return;
        }
        if self.moving.is_some() {
            return;
        }
        // Escape leaves what lies over the work before it stops the work.
        if self.dismiss_in_whatsapp(cx) || self.dismiss_on_sheet(cx) {
            return;
        }
        if self.mail.is_open() && !self.settings.is_open() && !self.upgrade.is_open() {
            self.close_mail(cx);
            return;
        }
        if self.settings.is_open() && !self.upgrade.is_open() && self.first_run_step(cx).is_some() {
            self.close_settings(cx);
            return;
        }
        if self.bar.read(cx).is_working() {
            self.stop_request(cx);
            return;
        }
        if self.first_run_step(cx) == Some(FirstRunStep::Build) {
            self.stop_request(cx);
            return;
        }
        // The list takes Escape only while it can be seen, never from under something else.
        let list_shows = matches!(self.current_place(), Place::List(_))
            && !self.settings.is_open()
            && !self.whatsapp.is_open()
            && !self.sheet_takes_whole_view(window);
        if list_shows && self.list.update(cx, |list, cx| list.dismiss(cx)) {
            return;
        }
        if self.bar.read(cx).is_done() {
            self.bar.update(cx, |bar, cx| bar.dismiss(window, cx));
        } else if self.upgrade.is_open() {
            self.close_upgrade(cx);
        } else if self.whatsapp.is_open() {
            self.close_whatsapp(cx);
        } else if self.settings.is_open() {
            self.close_settings(cx);
        } else if !self.sheets.is_empty() {
            self.back(cx);
        } else {
            self.list.update(cx, |list, cx| list.clear_cursor(cx));
            self.today.update(cx, |today, cx| today.clear_cursor(cx));
        }
        if self.preview {
            cx.propagate();
        }
    }

    /// Escape on a sheet that is in sight: closes what is open in a chat on it. Returns
    /// whether there was something.
    fn dismiss_on_sheet(&mut self, cx: &mut Context<Self>) -> bool {
        let covered = self.settings.is_open()
            || self.mail.is_open()
            || self.whatsapp.is_open()
            || self.upgrade.is_open();
        let sheet = self.sheets.last().filter(|_| !covered);
        let sheet = sheet.map(|open| open.view.clone());
        sheet.is_some_and(|sheet| sheet.update(cx, |sheet, cx| sheet.dismiss(cx)))
    }

    /// Whether a text field has the keys, so what is typed and Cmd+Z belong to the field.
    fn text_field_has_keys(window: &Window) -> bool {
        window.context_stack().iter().any(|context| {
            context.contains("TextInput")
                || context.contains("NumberField")
                || context.contains("LongTextInput")
        })
    }

    /// Typing goes to the bar unless the focused element sits in a text field's key context.
    /// When it does, the field itself takes what is typed and this leaves the key alone.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        if self.sign_in_screen(cx).is_some() {
            return;
        }
        if self.tour.is_some() {
            cx.stop_propagation();
            return;
        }
        if self.upgrade.is_open() || self.moving.is_some() || self.bar_is_covered(cx) {
            return;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform
            || keystroke.modifiers.control
            || keystroke.modifiers.function
        {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        if text.trim().is_empty() || text.chars().any(char::is_control) {
            return;
        }
        if self.bar.read(cx).has_keyboard(window, cx)
            || Self::text_field_has_keys(window)
            || self
                .file
                .as_ref()
                .is_some_and(|open| open.view.read(cx).has_keyboard(window))
        {
            return;
        }
        if self
            .bar
            .update(cx, |bar, cx| bar.type_text(text, window, cx))
        {
            cx.stop_propagation();
        }
    }

    fn paste_in_bar(&mut self, _: &PasteInBar, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview {
            cx.propagate();
            return;
        }
        if self.sign_in_screen(cx).is_some()
            || self.bar.read(cx).has_keyboard(window, cx)
            || Self::text_field_has_keys(window)
            || self.bar_is_covered(cx)
        {
            return;
        }
        self.bar.update(cx, |bar, cx| bar.paste(window, cx));
    }

    /// Whether an open sheet takes the whole view, leaving no list beside it for the
    /// keyboard to move in. A record open in a pane beside a wide list does not.
    fn sheet_takes_whole_view(&self, window: &Window) -> bool {
        self.sheets.last().is_some_and(|open| {
            !(open.from_list
                && matches!(self.current_place(), Place::List(_))
                && self.room.width(window) >= 1000.0)
        })
    }

    fn move_down(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.bar.read(cx).reply_scrolls() {
            self.bar
                .update(cx, |bar, cx| bar.scroll_reply_line(true, cx));
            return;
        }
        self.move_cursor(1, window, cx);
    }

    fn move_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.bar.read(cx).reply_scrolls() {
            self.bar
                .update(cx, |bar, cx| bar.scroll_reply_line(false, cx));
            return;
        }
        self.move_cursor(-1, window, cx);
    }

    fn move_page_down(&mut self, _: &MovePageDown, window: &mut Window, cx: &mut Context<Self>) {
        if self.bar.read(cx).reply_scrolls() {
            self.bar
                .update(cx, |bar, cx| bar.scroll_reply_page(true, cx));
            return;
        }
        self.move_cursor_page(true, window, cx);
    }

    fn move_page_up(&mut self, _: &MovePageUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.bar.read(cx).reply_scrolls() {
            self.bar
                .update(cx, |bar, cx| bar.scroll_reply_page(false, cx));
            return;
        }
        self.move_cursor_page(false, window, cx);
    }

    fn move_to_first(&mut self, _: &MoveToFirst, window: &mut Window, cx: &mut Context<Self>) {
        if self.bar.read(cx).reply_scrolls() {
            self.bar
                .update(cx, |bar, cx| bar.scroll_reply_to_end(false, cx));
            return;
        }
        self.move_cursor_to_end(false, window, cx);
    }

    fn move_to_last(&mut self, _: &MoveToLast, window: &mut Window, cx: &mut Context<Self>) {
        if self.bar.read(cx).reply_scrolls() {
            self.bar
                .update(cx, |bar, cx| bar.scroll_reply_to_end(true, cx));
            return;
        }
        self.move_cursor_to_end(true, window, cx);
    }

    /// Moves the keyboard's row in the view that is showing. A sheet that takes the whole
    /// view and Settings have none.
    fn move_cursor(&mut self, by: isize, window: &Window, cx: &mut Context<Self>) {
        if self.key_goes_to_whatsapp(cx) {
            return;
        }
        if self.sheet_takes_whole_view(window)
            || self.settings.is_open()
            || self.moving.is_some()
            || self.mail.is_open()
            || self.whatsapp.is_open()
            || self.file.is_some()
        {
            return;
        }
        match self.current_place() {
            Place::List(_) => self.list.update(cx, |list, cx| list.move_cursor(by, cx)),
            Place::Page(_) => self.page.update(cx, |page, cx| page.scroll_step(by, cx)),
            Place::Today => self.today.update(cx, |today, cx| today.move_cursor(by, cx)),
            Place::Scheduled => {}
        }
    }

    /// Moves the keyboard's row a screenful in the view that is showing. A sheet that takes
    /// the whole view and Settings have none.
    fn move_cursor_page(&mut self, down: bool, window: &Window, cx: &mut Context<Self>) {
        if self.key_goes_to_whatsapp(cx) {
            return;
        }
        if self.sheet_takes_whole_view(window)
            || self.settings.is_open()
            || self.moving.is_some()
            || self.mail.is_open()
            || self.whatsapp.is_open()
            || self.file.is_some()
        {
            return;
        }
        match self.current_place() {
            Place::List(_) => self
                .list
                .update(cx, |list, cx| list.move_cursor_page(down, cx)),
            Place::Page(_) => self.page.update(cx, |page, cx| page.scroll_page(down, cx)),
            Place::Today => self
                .today
                .update(cx, |today, cx| today.move_cursor_page(down, cx)),
            Place::Scheduled => {}
        }
    }

    /// Puts the keyboard on the first or the last row of the view that is showing. A sheet
    /// that takes the whole view and Settings have none.
    fn move_cursor_to_end(&mut self, last: bool, window: &Window, cx: &mut Context<Self>) {
        if self.key_goes_to_whatsapp(cx) {
            return;
        }
        if self.sheet_takes_whole_view(window)
            || self.settings.is_open()
            || self.moving.is_some()
            || self.mail.is_open()
            || self.whatsapp.is_open()
            || self.file.is_some()
        {
            return;
        }
        match self.current_place() {
            Place::List(_) => self
                .list
                .update(cx, |list, cx| list.move_cursor_to_end(last, cx)),
            Place::Page(_) => self
                .page
                .update(cx, |page, cx| page.scroll_to_end(last, cx)),
            Place::Today => self
                .today
                .update(cx, |today, cx| today.move_cursor_to_end(last, cx)),
            Place::Scheduled => {}
        }
    }

    fn open_row(&mut self, _: &OpenRow, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.bar.read(cx).review_row() {
            self.bar.update(cx, |bar, cx| bar.dismiss(window, cx));
            self.reveal_today_row(row, cx);
            return;
        }
        if self.key_goes_to_whatsapp(cx) {
            return;
        }
        if self.sheet_takes_whole_view(window)
            || self.settings.is_open()
            || self.moving.is_some()
            || self.mail.is_open()
            || self.whatsapp.is_open()
            || self.file.is_some()
        {
            return;
        }
        match self.current_place() {
            Place::List(_) => self.list.update(cx, |list, cx| list.open_cursor(cx)),
            Place::Scheduled | Place::Page(_) => {}
            Place::Today => self.today.update(cx, |today, cx| today.toggle_cursor(cx)),
        }
    }
}

/// The names on the cards of Today's waiting rows, one for each card line, in row id order.
fn waiting_lines(today: &[TodayItem]) -> Vec<String> {
    let mut asking: Vec<&TodayItem> = today.iter().filter(|item| item.asks()).collect();
    asking.sort_by_key(|item| item.id);
    let mut lines = Vec::new();
    for item in asking {
        match item.proof.as_ref().filter(|proof| !proof.lines.is_empty()) {
            Some(proof) => lines.extend(proof.lines.iter().map(|line| line.name.clone())),
            None => lines.push(item.name.clone()),
        }
    }
    lines
}

/// What Settings is told about the signed-in account.
fn account_details(standing: &AccountStanding) -> Option<AccountDetails> {
    match standing {
        AccountStanding::SignedIn { email, name } => Some(AccountDetails {
            email: email.clone(),
            name: name.clone(),
        }),
        AccountStanding::NotAsked | AccountStanding::SignedOut { .. } => None,
    }
}

/// What Settings is told about the AI from its standing.
fn ai_details(standing: &AiStanding) -> AiDetails {
    AiDetails {
        name: standing.name.clone(),
        version: standing.version.clone(),
        state: standing.state,
        sign_in: standing.sign_in.clone(),
        setup_url: standing.setup_page.clone(),
    }
}

/// The part of a set-up under way, as Settings names it.
fn setup_step(step: CoreSetupStep) -> SetupStep {
    match step {
        CoreSetupStep::Installing => SetupStep::Installing,
        CoreSetupStep::SigningIn => SetupStep::SigningIn,
    }
}

/// The part of a set-up that did not get through, as Settings names it.
fn setup_failure(failed: FailedSetup) -> SetupFailure {
    SetupFailure {
        step: setup_step(failed.step),
        reason: match failed.why {
            CoreSetupFailure::NotStarted => SetupFailureReason::CouldNotStart,
            CoreSetupFailure::Failed => SetupFailureReason::Failed,
            CoreSetupFailure::TookTooLong => SetupFailureReason::TookTooLong,
        },
    }
}

/// How the Connect step stands for the store: a choice between the offered AIs when there is
/// more than one, otherwise how the one AI stands.
fn connect_screen_state(store: &Store) -> ConnectState {
    if store.ais().len() <= 1 {
        return connect_state(store.ai(), store.setup(), store.is_setting_up());
    }
    let Some(ai) = store.ai() else {
        return ConnectState::Checking;
    };
    if store.is_setting_up() && store.setup().step.is_none() {
        return ConnectState::Checking;
    }
    let name = ai.name.clone();
    if let Some(step) = store.setup().step {
        return match step {
            CoreSetupStep::Installing => ConnectState::Installing { name },
            CoreSetupStep::SigningIn => ConnectState::SigningIn { name },
        };
    }
    if let Some(failed) = store.setup().failed {
        let SetupFailure { step, reason } = setup_failure(failed);
        return ConnectState::Failed {
            sentence: failure_line(&name, step, reason),
        };
    }
    let setup = store.setup();
    let action = match ai.state {
        AiState::Ready => ChooseAction::Continue,
        AiState::NotInstalled if setup.can_install => ChooseAction::Connect,
        AiState::NotSignedIn if setup.can_sign_in => ChooseAction::SignIn,
        state => {
            return ConnectState::Other {
                sentence: state_line(&ai.name, state),
            };
        }
    };
    let chosen = store.chosen_ai().unwrap_or(ai.adapter.as_str()).to_string();
    let ais = store
        .ais()
        .iter()
        .map(|standing| ChoiceRow {
            adapter: standing.adapter.clone(),
            name: standing.name.clone(),
            status: ai_state_words(standing.state).to_string(),
        })
        .collect();
    ConnectState::Choose(ChooseState {
        ais,
        chosen,
        name: ai.name.clone(),
        action,
        picking: store.is_picking_ai(),
    })
}

/// How one offered AI's state reads at the end of a choice row.
fn ai_state_words(state: AiState) -> &'static str {
    match state {
        AiState::Ready => "Ready",
        AiState::NotSignedIn => "Not signed in",
        AiState::NotInstalled => "Not installed",
        AiState::Unknown => "Checking",
    }
}

/// How connecting the AI stands, by how the AI and its set-up stand.
fn connect_state(ai: Option<&AiStanding>, setup: &AiSetup, setting_up: bool) -> ConnectState {
    let Some(ai) = ai else {
        return ConnectState::Checking;
    };
    if setting_up && setup.step.is_none() {
        return ConnectState::Checking;
    }
    let name = ai.name.clone();
    if let Some(step) = setup.step {
        return match step {
            CoreSetupStep::Installing => ConnectState::Installing { name },
            CoreSetupStep::SigningIn => ConnectState::SigningIn { name },
        };
    }
    if let Some(failed) = setup.failed {
        let SetupFailure { step, reason } = setup_failure(failed);
        return ConnectState::Failed {
            sentence: failure_line(&ai.name, step, reason),
        };
    }
    match ai.state {
        AiState::NotInstalled if setup.can_install => ConnectState::Offer {
            name,
            sign_in_only: false,
        },
        AiState::NotSignedIn if setup.can_sign_in => ConnectState::Offer {
            name,
            sign_in_only: true,
        },
        state => ConnectState::Other {
            sentence: state_line(&ai.name, state),
        },
    }
}

/// The note the Describe screen shows: the first that applies of what a failed Today row says
/// went wrong, then the answer or failure of the newest work asked of the AI once it is over.
fn describe_note(today: &[TodayItem], turns: &[Turn]) -> Option<String> {
    let failed = today
        .iter()
        .filter(|item| item.state == ItemState::Failed)
        .max_by_key(|item| item.id);
    if let Some(failed) = failed {
        let words = failed.plan.trim();
        if !words.is_empty() {
            return Some(words.to_string());
        }
    }
    let turn = turns.last()?;
    if !turn.state.is_over() {
        return None;
    }
    match turn.state {
        TurnState::Completed => {
            let answer = turn
                .summary
                .as_deref()
                .map(reply_text)
                .filter(|words| !words.is_empty())
                .unwrap_or_else(|| "Done.".to_string());
            Some(answer)
        }
        TurnState::Failed => Some(failure_sentence(turn)),
        TurnState::Stopped | TurnState::Queued | TurnState::Running => None,
    }
}

/// The few words at the right of the bar, with how many held asks wait after this one.
fn status_with_more(status: &str, more: usize) -> String {
    if more > 0 {
        format!("{status}, then {more} more")
    } else {
        status.to_string()
    }
}

/// The few words at the right of the working bar for a turn that is not over.
fn status_words(turn: &Turn) -> &'static str {
    match turn.state {
        TurnState::Queued => "Waiting",
        TurnState::Running => match turn.activity.as_deref() {
            Some("guide") => "Reading how Blank works",
            Some("workspace" | "read" | "today") => "Reading your workspace",
            Some("plan") => "Planning",
            Some("write") => "Writing",
            Some("try_change") => "Trying the change",
            Some("look") => "Looking at the screens",
            Some("propose_change" | "propose_rows" | "fact") => "Preparing it for Today",
            Some("file_tools" | "file_tool") => "Working on a file",
            _ => "Thinking",
        },
        _ => "Thinking",
    }
}

/// Whether a tour starts now that the first run's step moved from `previous` to `step`.
/// Only a window whose own Approve was pressed starts one, and never when the workspace
/// could not be opened.
fn tour_begins(
    previous: Option<FirstRunStep>,
    step: Option<FirstRunStep>,
    approved: bool,
    failed: bool,
) -> bool {
    previous == Some(FirstRunStep::Ready) && step.is_none() && approved && !failed
}

/// Whether the running turn uses a tool that works on a file.
fn works_on_file(turn: &Turn) -> bool {
    matches!(turn.state, TurnState::Running)
        && matches!(turn.activity.as_deref(), Some("file_tools" | "file_tool"))
}

/// The sentence the bar shows when a turn failed.
fn failure_sentence(turn: &Turn) -> String {
    match turn.failure {
        Some(TurnFailure::NotInstalled) => "The AI is not installed on this computer.".to_string(),
        Some(TurnFailure::NotSignedIn) => "The AI is not signed in on this computer.".to_string(),
        Some(TurnFailure::Limit) => {
            "The AI has reached its limit for now. Try again later.".to_string()
        }
        Some(TurnFailure::Restarted) => "Blank was closed before this was finished.".to_string(),
        Some(TurnFailure::Agent) | None => turn
            .error
            .as_deref()
            .map(reply_text)
            .filter(|words| !words.is_empty())
            .unwrap_or_else(|| "The AI could not do this.".to_string()),
    }
}

/// The words of a reply or a failure as the bar shows them: every kind of line break kept,
/// tabs as spaces, no spaces left at the ends of lines, no empty lines at the start or the
/// end, and no more than one empty line in a row.
fn reply_text(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut shown = String::new();
    let mut blank = false;
    for raw in text.split('\n') {
        let line = raw.replace('\t', " ");
        let line = line.trim_end_matches(' ');
        if line.is_empty() {
            if !shown.is_empty() {
                blank = true;
            }
            continue;
        }
        if blank {
            shown.push('\n');
            blank = false;
        }
        if !shown.is_empty() {
            shown.push('\n');
        }
        shown.push_str(line);
    }
    shown
}

/// A count the way people write it: 1,284.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// How the first-run screen takes the room its parent gives it.
fn first_run_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
}

/// How a file takes the room its parent gives it.
fn file_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

/// How the mail screen takes the room its parent gives it.
fn mail_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_row()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

/// How the connect screen takes the room its parent gives it.
fn mail_connect_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
}

/// How Settings takes the room its parent gives it.
fn settings_style() -> StyleRefinement {
    StyleRefinement::default()
        .relative()
        .flex()
        .flex_row()
        .flex_1()
        .min_h_0()
}

/// How a page takes the room its parent gives it.
fn page_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
}

/// How a record takes the room its parent gives it, alone or in a pane.
fn sheet_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

/// How a screen's reusable view takes the room its parent gives it.
fn list_style() -> StyleRefinement {
    StyleRefinement::default()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
}

impl BlankWindow {
    /// The root of the window, carrying its keys, its actions and its base styling.
    fn root(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        div()
            .id("blank-window")
            .relative()
            .key_context(if self.tour.is_some() {
                "Tour"
            } else {
                "BlankWindow"
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::open_settings_action))
            .on_action(cx.listener(Self::open_file_action))
            .on_action(cx.listener(Self::new_excel_file_action))
            .on_action(cx.listener(Self::new_word_file_action))
            .on_action(cx.listener(Self::new_pdf_action))
            .on_drop(cx.listener(Self::files_dropped))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::paste_in_bar))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_page_down))
            .on_action(cx.listener(Self::move_page_up))
            .on_action(cx.listener(Self::move_to_first))
            .on_action(cx.listener(Self::move_to_last))
            .on_action(cx.listener(Self::open_row))
            .on_action(cx.listener(Self::undo_hand_change_action))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .on_action(cx.listener(Self::focus_list_search))
            .on_key_down(cx.listener(Self::key_down))
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.bg)
            .text_color(colors.ink)
            .font_family(UI_FONT)
            .text_body()
            .font_features(ui_font_features())
            .child(self.room.probe(cx.entity().downgrade()))
    }
}

impl Focusable for BlankWindow {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BlankWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        self.viewport_width = self.room.width(window);
        if self.refocus_window {
            self.refocus_window = false;
            self.focus_handle.focus(window, cx);
        }
        let mut root = self.root(cx);
        if self.sign_in_screen(cx).is_some() {
            return root.child(self.sign_in.clone()).into_any_element();
        }
        if !self.preview
            && let Some(ended) = &self.ended
        {
            return root
                .child(TopBar::new().brand())
                .child(ended.clone())
                .into_any_element();
        }
        let place = self.current_place();
        let active_list = match &place {
            Place::Today | Place::Scheduled | Place::Page(_) => None,
            Place::List(id) => self.workspace.lists.iter().find(|list| &list.id == id),
        };
        let active_page = matches!(&place, Place::Page(_));
        let title = self.place_title();
        let cloud_opening = self.cloud_opening(cx);
        let opening_screen = cloud_opening.map(|opening| self.cloud_opening_screen(opening, cx));

        let waiting = self.today.read(cx).waiting();
        let today_empty = self.today.read(cx).is_empty();
        let phase = self
            .store
            .as_ref()
            .map(|store| store.read(cx).phase().clone());
        let first_run_step = self.first_run_step(cx);
        let first_run_showing = first_run_step.is_some();
        let business_opening = matches!(&phase, Some(Phase::Opening | Phase::Restarting));
        let top_bar_snap = self.top_bar_snap || first_run_showing || business_opening;
        self.top_bar_snap = first_run_showing || business_opening;
        let ai_allowed = self.ai_allowed(cx);
        if first_run_step.is_some() || !ai_allowed {
            *self.bar_bounds.borrow_mut() = None;
        }
        let mut top_bar = TopBar::new().motion(!top_bar_snap);
        if self.preview {
            top_bar = top_bar.pane();
        }
        let moving = self.moving.as_ref().map(|open| open.view.clone());
        let moving_open = moving.is_some();
        if moving_open {
            top_bar = top_bar.brand();
        } else if let Some(step) = first_run_step {
            let states = match step {
                FirstRunStep::Connect => [StepState::Now, StepState::Later, StepState::Later],
                FirstRunStep::Describe => [StepState::Done, StepState::Now, StepState::Later],
                FirstRunStep::Build | FirstRunStep::Ready => {
                    [StepState::Done, StepState::Done, StepState::Now]
                }
            };
            let words = ["Connect", "Describe", "Build"];
            for (word, state) in words.into_iter().zip(states) {
                top_bar = top_bar.step(TopBarStep::new(word).state(state));
            }
        } else {
            if !self.preview {
                top_bar = top_bar.brand();
            }
            // Email, WhatsApp and Settings cover the place under them, so only their own mark
            // is lit.
            let place_shows =
                !self.mail.is_open() && !self.whatsapp.is_open() && !self.settings.is_open();
            let today = TopBarMark::new("top-bar-today", "Today")
                .active(place_shows && matches!(&place, Place::Today))
                .on_click(cx.listener(|this, _, _, cx| this.go_to_tab(Place::Today, cx)));
            let today = if waiting > 0 {
                today.badge(u64::try_from(waiting).unwrap_or(u64::MAX))
            } else {
                today
            };
            top_bar = top_bar.mark(today);
            for page in &self.workspace.pages {
                let page_id = page.id.clone();
                let active = place_shows && matches!(&place, Place::Page(open) if open == &page.id);
                let mark = TopBarMark::new(format!("top-bar-page:{}", page.id), page.name.clone())
                    .active(active)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go_to_tab(Place::Page(page_id.clone()), cx)
                    }));
                top_bar = top_bar.mark(mark);
            }
            for list in &self.workspace.lists {
                let list_id = list.id.clone();
                let active = place_shows && matches!(&place, Place::List(open) if open == &list.id);
                let mark = TopBarMark::new(format!("top-bar-list:{}", list.id), list.name.clone())
                    .active(active)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go_to_tab(Place::List(list_id.clone()), cx)
                    }));
                let mark = match list.count {
                    Some(count) => mark.count(grouped(count)),
                    None => mark,
                };
                top_bar = top_bar.mark(mark);
            }
            let scheduled = TopBarMark::new("top-bar-scheduled", "Scheduled")
                .active(place_shows && matches!(&place, Place::Scheduled))
                .on_click(cx.listener(|this, _, _, cx| this.go_to_tab(Place::Scheduled, cx)));
            top_bar = top_bar.mark(scheduled);
            if !self.preview && !self.settings.is_open() && self.file.is_none() {
                if let Some(notice) = self.cloud_notice(cx) {
                    match notice {
                        CloudNotice::Reconnecting => {
                            top_bar = top_bar.notice(TopBarNotice::new(
                                "top-bar-cloud-reconnecting",
                                "Reconnecting…",
                            ));
                        }
                        CloudNotice::NoConnection => {
                            let try_now = Button::new("top-bar-cloud-try-now", "Try now")
                                .plain()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(store) = &this.store {
                                        store.update(cx, |store, _| store.try_line_now());
                                    }
                                }));
                            top_bar = top_bar.notice(
                                TopBarNotice::new(
                                    "top-bar-cloud-no-connection",
                                    "No connection. Blank keeps trying.",
                                )
                                .button(try_now),
                            );
                        }
                    }
                } else if let Some(plan) = self.cloud_plan(cx) {
                    match plan {
                        CloudPlan::NotMoved => {
                            let move_now = Button::new("top-bar-cloud-move-now", "Move now")
                                .plain()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(store) = &this.store {
                                        store.update(cx, |store, cx| store.start_move(cx));
                                    }
                                }));
                            top_bar = top_bar.notice(
                                TopBarNotice::new(
                                    "top-bar-cloud-not-moved",
                                    "Your business isn't on Cloud yet.",
                                )
                                .button(move_now),
                            );
                        }
                        CloudPlan::Moved => {
                            let open = Button::new("top-bar-cloud-open", "Open").plain().on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(store) = &this.store {
                                        store.update(cx, |store, cx| store.open_paid_cloud(cx));
                                    }
                                }),
                            );
                            top_bar = top_bar.notice(
                                TopBarNotice::new(
                                    "top-bar-cloud-moved",
                                    "Your business is on Cloud.",
                                )
                                .button(open),
                            );
                        }
                    }
                } else if self.notice_needed(cx) {
                    top_bar = top_bar.notice(
                        TopBarNotice::new("top-bar-notice", "Connect your AI").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.open_settings_on(Some(SettingsPart::Ai), cx)
                            }),
                        ),
                    );
                } else {
                    let update = self.update_status(cx);
                    if let UpdatePhase::Ready { version } = update.phase {
                        let restart = Button::new("top-bar-update-restart", "Restart")
                            .plain()
                            .disabled(update.restarting)
                            .on_click(cx.listener(|this, _, _, cx| this.restart_into_update(cx)));
                        top_bar = top_bar.notice(
                            TopBarNotice::new(
                                "top-bar-update-notice",
                                format!("Blank {version} is ready."),
                            )
                            .button(restart),
                        );
                    }
                }
            }
            if !self.preview
                && matches!(&place, Place::Today)
                && self.sheets.is_empty()
                && !self.settings.is_open()
                && !self.mail.is_open()
                && !self.whatsapp.is_open()
                && self.file.is_none()
                && let Some(day) = self.aside()
            {
                top_bar = top_bar.aside(day);
            }
        }

        if !moving_open && !self.preview {
            let mail_unread = self
                .store
                .as_ref()
                .map(|store| store.read(cx).mail_unread())
                .unwrap_or(0);
            let (marks_whatsapp, marks_settings) = self.marks_at_the_end(cx);
            let chats_waiting = self
                .store
                .as_ref()
                .map(|store| store.read(cx).whatsapp_counts().not_answered)
                .unwrap_or(0);
            if first_run_step.is_none() {
                top_bar = top_bar
                    .whatsapp(chats_waiting, marks_whatsapp)
                    .on_whatsapp_click(cx.listener(|this, _, _, cx| this.open_whatsapp(cx)));
            }
            top_bar = top_bar
                .record_tabs(self.top_bar_bounds.clone())
                .email(mail_unread, self.mail.is_open())
                .on_email_click(cx.listener(|this, _, _, cx| this.open_mail(cx)))
                .settings(marks_settings)
                .on_settings_click(cx.listener(|this, _, _, cx| this.open_settings(cx)));
        }

        let chosen_scope = self.current_scope();
        let mut header = ViewHeader::new(title);
        // A list split into two or more processes offers them beside its title, unless
        // its board is by that same column and is on screen.
        if let Some(list) = active_list.filter(|list| list.scopes.len() > 1)
            && !(self.list.read(cx).shows_board() && self.list.read(cx).board_by_scope())
        {
            let all = HeaderScope::new("scope-all", "All")
                .chosen(chosen_scope.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.choose_scope(None, cx)));
            header = header.scope(match list.count {
                Some(count) => all.count(grouped(count)),
                None => all,
            });
            for (index, scope) in list.scopes.iter().enumerate() {
                let name = scope.name.clone();
                header = header.scope(
                    HeaderScope::new(("scope", index), scope.name.clone())
                        .count(grouped(scope.count))
                        .chosen(chosen_scope.as_deref() == Some(scope.name.as_str()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_scope(Some(name.clone()), cx)
                        })),
                );
            }
        }
        if let Some(list) = active_list {
            let choices = self
                .chosen_finds
                .borrow()
                .get(&list.id)
                .cloned()
                .unwrap_or_default();
            for (index, view) in list.views.iter().enumerate() {
                let chosen = choices.view.as_deref() == Some(view.name.as_str());
                let changed = chosen && view_changed(view, &choices);
                let apply = view.clone();
                let scope = HeaderScope::new(("view", index), view.name.clone())
                    .chosen(chosen)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if chosen && !changed {
                            this.list.update(cx, |list, cx| list.leave_view(cx));
                        } else {
                            this.list
                                .update(cx, |list, cx| list.apply_view(apply.clone(), cx));
                        }
                    }));
                header = header.view(if changed {
                    scope.note("changed")
                } else {
                    scope
                });
            }
        }
        if active_list.is_some() {
            let switch = self
                .list
                .update(cx, |list, cx| list.views_switch(window, cx));
            let search = self
                .list
                .update(cx, |list, cx| list.search_element(window, cx));
            let field = match switch {
                Some(switch) => div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(switch)
                    .child(search)
                    .into_any_element(),
                None => search,
            };
            header = header.field(field);
            let filter = Button::new("list-filter-action", "Filter")
                .plain()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.list.update(cx, |list, cx| list.toggle_filters(cx));
                }));
            header = header.action(filter);
        }
        if !matches!(&place, Place::Today | Place::Scheduled)
            && let Some(aside) = self.aside()
        {
            header = header.aside(aside);
        }
        let settings_open = self.settings.is_open() || moving_open;
        let file = self.file.as_ref().map(|open| open.view.clone());
        let file_open = file.is_some();
        let pane_sheet = match (&place, self.sheets.last()) {
            (Place::List(_), Some(open)) if open.from_list && self.viewport_width >= 1000.0 => {
                Some(open.view.clone())
            }
            _ => None,
        };
        let mailbox = match &self.store {
            Some(store) => store.read(cx).mailbox().cloned(),
            None => Some(self.mail_preview.clone().unwrap_or(Mailbox::None)),
        };
        let back = match first_run_step {
            Some(_) => "Back".to_string(),
            None => self.place_title(),
        };
        let settings_view = self.settings.draw("settings-leave", Side::None, |open, _| {
            div()
                .flex()
                .flex_col()
                .size_full()
                .min_h_0()
                .bg(colors.bg)
                .child(open.view.clone().cached(settings_style()))
        });
        let upgrade_view = self.upgrade.draw("upgrade-leave", Side::None, |open, _| {
            div()
                .flex()
                .flex_col()
                .size_full()
                .min_h_0()
                .bg(colors.bg)
                .child(open.view.clone())
        });
        let mail_view = self.mail.draw("mail-leave", Side::None, |open, _| {
            let view: AnyElement = match &mailbox {
                Some(Mailbox::Connected {
                    standing: MailStanding::Refused,
                    ..
                }) if open.connecting_again => open
                    .connect
                    .clone()
                    .cached(mail_connect_style())
                    .into_any_element(),
                Some(Mailbox::Connected { .. }) => {
                    open.view.clone().cached(mail_style()).into_any_element()
                }
                Some(Mailbox::None) | None => open
                    .connect
                    .clone()
                    .cached(mail_connect_style())
                    .into_any_element(),
            };
            // The connect screen leads back as Settings does. A mailbox needs that only in a
            // first run, which has no tabs to leave it by.
            let mailbox_shown = match &mailbox {
                Some(Mailbox::Connected { standing, .. }) => {
                    *standing != MailStanding::Refused || !open.connecting_again
                }
                Some(Mailbox::None) | None => false,
            };
            let mut root = div().flex().flex_col().size_full().min_h_0().bg(colors.bg);
            if !(!first_run_showing && mailbox_shown) {
                root = root.child(
                    div().flex().flex_none().pt(px(16.0)).px(px(26.0)).child(
                        BackLink::new("mail-back", back.clone())
                            .on_click(cx.listener(|this, _, _, cx| this.close_mail(cx))),
                    ),
                );
            }
            root.child(div().flex().flex_col().flex_1().min_h_0().child(view))
        });
        let mail_open = self.mail.is_open();
        let bar_showing = !self.preview
            && first_run_step.is_none()
            && ai_allowed
            && !moving_open
            && !mail_open
            && (!settings_open || self.whatsapp.is_open() || self.whatsapp_in_settings(cx));
        let whatsapp_open = self.whatsapp.is_open();
        self.whatsapp_in_sight(cx);
        let keeps_bar = self.whatsapp_keeps_bar(cx);
        let whatsapp_view = self.whatsapp.draw();
        let call_row = self.call_row(bar_showing, cx);

        if first_run_showing {
            self.screen_skip = true;
        }
        let pane_open_now = pane_sheet.is_some();
        let pane_show = pane_open_now
            || (self.pane_leaving
                && matches!(&place, Place::List(_))
                && self.viewport_width >= 1000.0);
        let pane_skip_content = self.pane_opening || !pane_open_now;
        let pane_drawn = if pane_show {
            self.pane_leave
                .draw("list-pane", Side::Right, |view, open| {
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .bg(colors.bg)
                        .border_l_1()
                        .border_color(colors.line)
                        .child(
                            Appear::new(
                                ("pane-sheet", view.entity_id()),
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h_0()
                                    .min_w_0()
                                    .child(view.clone().cached(sheet_style())),
                            )
                            .from(Side::Below)
                            .distance(4.0)
                            .duration(QUICK)
                            .skip(pane_skip_content || !open),
                        )
                })
        } else {
            None
        };
        self.pane_opening = false;
        let (pane_for_row, pane_for_overlay) = if pane_open_now {
            (pane_drawn, None)
        } else {
            (None, pane_drawn)
        };
        if !pane_open_now && pane_for_overlay.is_none() {
            self.pane_leaving = false;
        }
        let screen_key = if first_run_showing {
            ElementId::from("screen-first-run")
        } else if pane_sheet.is_some() {
            ElementId::from(match &place {
                Place::Today => "place-today".to_string(),
                Place::Scheduled => "place-scheduled".to_string(),
                Place::List(id) => format!("place-list:{id}"),
                Place::Page(id) => format!("place-page:{id}"),
            })
        } else if let Some(open) = self.sheets.last() {
            ElementId::from(("sheet-screen", open.view.entity_id()))
        } else {
            ElementId::from(match &place {
                Place::Today => "place-today".to_string(),
                Place::Scheduled => "place-scheduled".to_string(),
                Place::List(id) => format!("place-list:{id}"),
                Place::Page(id) => format!("place-page:{id}"),
            })
        };
        let mut screen = div().flex().flex_col().flex_1().min_h_0().min_w_0();
        if first_run_showing {
            screen = screen.child(self.first_run.clone().cached(first_run_style()));
        } else if pane_open_now {
            let mut row = div().flex().flex_row().flex_1().min_h_0().min_w_0().child(
                div()
                    .flex()
                    .flex_col()
                    .flex_grow(1.5)
                    .flex_shrink(1.0)
                    .flex_basis(px(0.0))
                    .min_h_0()
                    .min_w_0()
                    .child(header)
                    .child(self.list.clone().cached(list_style())),
            );
            if let Some(pane_view) = pane_for_row {
                row = row.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .flex_basis(px(0.0))
                        .min_h_0()
                        .min_w_0()
                        .child(pane_view),
                );
            }
            screen = screen.child(row);
        } else if let Some(open) = self.sheets.last() {
            screen = screen.child(open.view.clone().cached(sheet_style()));
        } else {
            if !matches!(&place, Place::Today | Place::Scheduled) {
                screen = screen.child(header);
            }
            if active_list.is_some() {
                screen = screen.child(self.list.clone().cached(list_style()));
            } else if active_page {
                screen = screen.child(self.page.clone().cached(page_style()));
            } else if matches!(&place, Place::Scheduled) {
                screen = screen.child(self.scheduled.clone());
            } else if let Some(opening) = opening_screen {
                screen = screen.child(opening);
            } else {
                match &phase {
                    Some(Phase::Opening | Phase::Restarting) => {
                        let widths = [1.0_f32, 0.84, 0.92, 0.70];
                        screen = screen.child(
                            div()
                                .flex()
                                .flex_col()
                                .w_full()
                                .gap(px(15.0))
                                .pt(px(20.0))
                                .px(px(26.0))
                                .pb(px(22.0))
                                .children(widths.into_iter().map(|share| {
                                    div()
                                        .flex_none()
                                        .h(px(9.0))
                                        .w(relative(share))
                                        .rounded(px(3.0))
                                        .bg(colors.bone)
                                })),
                        );
                    }
                    Some(Phase::Failed(reason)) => {
                        screen = screen.child(
                            div()
                                .flex()
                                .flex_col()
                                .pt(px(20.0))
                                .px(px(26.0))
                                .pb(px(22.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(7.0))
                                        .child(
                                            div()
                                                .flex_none()
                                                .size(px(7.0))
                                                .rounded(px(2.0))
                                                .bg(colors.status_late),
                                        )
                                        .child(
                                            div()
                                                .text_plan()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(colors.ink)
                                                .child("Blank could not open your workspace."),
                                        ),
                                )
                                .child(
                                    div()
                                        .mt(px(2.0))
                                        .max_w(px(360.0))
                                        .text_body()
                                        .text_color(colors.soft)
                                        .child(reason.clone()),
                                ),
                        );
                    }
                    _ if today_empty => {
                        screen = screen.child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .px(px(26.0))
                                .child(
                                    div()
                                        .max_w(px(360.0))
                                        .text_center()
                                        .text_body()
                                        .text_color(colors.soft)
                                        .child(if self.preview {
                                            "Nothing is waiting."
                                        } else {
                                            "Nothing is waiting. Paste an email, a note or a customer list below and Blank will prepare it for you to approve."
                                        }),
                                ),
                        );
                    }
                    _ => {
                        screen = screen.child(
                            self.today
                                .clone()
                                .cached(StyleRefinement::default().flex().flex_1().min_h_0()),
                        );
                    }
                }
            }
        }
        let screen_content = Appear::new(screen_key, screen)
            .from(self.screen_side)
            .distance(self.screen_distance)
            .duration(self.screen_duration)
            .skip(self.screen_skip || first_run_showing);

        let mut column = div()
            .relative()
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .h_full()
            .child(top_bar)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .when(moving_open, |this| {
                                this.when_some(moving, |this, view| this.child(view))
                            })
                            .when(!moving_open, |this| {
                                this.when(!settings_open && !mail_open && !whatsapp_open, |this| {
                                    this.when_some(file, |this, view| {
                                        this.child(view.cached(file_style()))
                                    })
                                    .when(
                                        !file_open,
                                        |this| {
                                            this.child(screen_content).when_some(
                                                pane_for_overlay,
                                                |this, view| {
                                                    this.child(
                                                        div()
                                                            .absolute()
                                                            .top_0()
                                                            .right_0()
                                                            .bottom_0()
                                                            .w(relative(0.4))
                                                            .flex()
                                                            .flex_col()
                                                            .child(view),
                                                    )
                                                },
                                            )
                                        },
                                    )
                                })
                                .when_some(settings_view, |this, view| {
                                    this.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size_full()
                                            .occlude()
                                            .child(view),
                                    )
                                })
                                .when_some(upgrade_view, |this, view| {
                                    this.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size_full()
                                            .occlude()
                                            .child(view),
                                    )
                                })
                                .when_some(whatsapp_view, |this, view| this.child(view))
                                .when_some(
                                    mail_view,
                                    |this, view| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .left_0()
                                                .size_full()
                                                .occlude()
                                                .child(view),
                                        )
                                    },
                                )
                            }),
                    )
                    .when(!first_run_showing, |this| {
                        this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right(px(16.0))
                                .bottom(px(4.0))
                                .flex()
                                .justify_end()
                                .child(self.toasts.clone()),
                        )
                    }),
            )
            .children(call_row)
            .when(bar_showing, |this| {
                let drawn = self.bar_bounds.clone();
                let bar = div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w_full()
                    .child(self.bar.clone())
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                *drawn.borrow_mut() = Some(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    );
                // A dialog that sends the person to the bar lies under it.
                if keeps_bar {
                    this.child(deferred(bar).with_priority(2))
                } else {
                    this.child(bar)
                }
            });
        let above_bar = match *self.bar_bounds.borrow() {
            Some(bounds) if bar_showing => bounds.size.height,
            _ => px(0.0),
        };
        if !self.preview {
            column = column.child(
                div()
                    .absolute()
                    .right(px(16.0))
                    .bottom(above_bar + self.call_height() + px(12.0))
                    .child(self.mail_write.clone()),
            );
        }
        root = root.child(
            div()
                .flex()
                .size_full()
                .min_h_0()
                .child(self.draw_sidebar(cx))
                .child(column),
        );
        if let Some(dialog) = self.whatsapp_dialog(window, cx) {
            root = root.child(dialog);
        }
        if !self.preview
            && let Some(tour) = self.tour.clone()
        {
            root = root.child(deferred(tour).with_priority(200));
        }
        root.into_any_element()
    }
}

/// Takes files handed to Blank from outside as they arrive and shows each in the window in
/// front, opening a window for it when Blank has none.
pub fn watch_inbox(cx: &mut App, inbox: crate::hand_over::Inbox) {
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        loop {
            let paths = inbox.take();
            if !paths.is_empty() {
                cx.update(|cx| {
                    for path in &paths {
                        open_file_in_front(cx, path);
                    }
                });
            }
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
        }
    })
    .detach();
}

/// Shows `path` in the window in front, opening a window for it when Blank has none, and
/// brings that window to the front.
pub fn open_file_in_front(cx: &mut App, path: &std::path::Path) {
    let handle = cx
        .active_window()
        .or_else(|| cx.window_stack().and_then(|stack| stack.into_iter().next()))
        .or_else(|| cx.windows().into_iter().next());
    if let Some(handle) = handle
        && let Ok(view) = handle.read::<BlankWindow, _, _>(&*cx, |view, _| view)
    {
        view.update(cx, |this, cx| this.open_file_from_outside(path, cx));
        cx.activate(true);
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    open_blank_window_with(cx, Some(path.to_path_buf()));
    cx.activate(true);
}

/// Installs native OS application menus.
pub fn install_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new(APP_NAME).items([
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(format!("Quit {APP_NAME}"), Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("Open file…", OpenFile),
            MenuItem::action("New Excel file…", NewExcelFile),
            MenuItem::action("New Word file…", NewWordFile),
            MenuItem::action("New PDF…", NewPdf),
        ]),
        Menu::new("Window").items([
            MenuItem::action("New Window", NewWindow),
            MenuItem::action("Close Window", CloseWindow),
        ]),
    ]);
}

/// Opens a new `blank` window with centered bounds and native titlebar chrome.
pub fn open_blank_window(cx: &mut App) {
    open_blank_window_with(cx, None);
}

/// Opens a new `blank` window with centered bounds and native titlebar chrome, showing the
/// file at `opening` in it when given.
pub fn open_blank_window_with(cx: &mut App, opening: Option<PathBuf>) {
    let window_number = WindowCounter::next_number(cx);
    let session = WorkspaceSession::new(window_number);
    let title = session.window_title();

    let mut bounds = Bounds::centered(
        None,
        size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
        cx,
    );
    let cascade = px(WINDOW_CASCADE_STEP * ((window_number - 1) % 6) as f32);
    // On whole pixels: with half a pixel the system makes the window one pixel taller.
    bounds.origin.x = bounds.origin.x.floor() + cascade;
    bounds.origin.y = bounds.origin.y.floor() + cascade;

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.0), px(14.0))),
        }),
        window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
        app_id: Some(APP_ID.to_string()),
        ..Default::default()
    };

    let store = Store::shared(cx);
    cx.open_window(options, move |window, cx| {
        let view = match store {
            Some(store) => cx.new(|cx| BlankWindow::with_store(store, window, cx)),
            None => cx.new(|cx| BlankWindow::new(Workspace::default(), Vec::new(), window, cx)),
        };
        if let Some(path) = &opening {
            view.update(cx, |this, cx| this.open_file_from_outside(path, cx));
        }
        view.focus_handle(cx).focus(window, cx);
        view
    })
    .detach_and_log_err(cx);
}

#[cfg(test)]
mod tests {
    use super::{FirstRunStep, reply_text, status_words, tour_begins};
    use blank_core::{Turn, TurnState};

    /// A tour starts only as the first run ends after this window's own approval.
    #[test]
    fn the_tour_starts_only_after_this_windows_approval() {
        assert!(tour_begins(Some(FirstRunStep::Ready), None, true, false));
        assert!(!tour_begins(Some(FirstRunStep::Ready), None, false, false));
        assert!(!tour_begins(Some(FirstRunStep::Ready), None, true, true));
        assert!(!tour_begins(
            Some(FirstRunStep::Ready),
            Some(FirstRunStep::Ready),
            true,
            false
        ));
        assert!(!tour_begins(None, None, true, false));
        assert!(!tour_begins(Some(FirstRunStep::Build), None, true, false));
    }

    /// The reply's lines are kept, with tidy ends and at most one empty line in a row.
    #[test]
    fn reply_text_keeps_lines_and_tidies_edges() {
        assert_eq!(
            reply_text("a\r\nb\rc\td  \n\n\n\n e \n\n"),
            "a\nb\nc d\n\n e"
        );
        assert_eq!(reply_text("\n \n\t\n"), "");
        assert_eq!(reply_text("**plain** - `text`"), "**plain** - `text`");
    }

    /// The working bar says in plain words what the AI is doing.
    #[test]
    fn status_words_follow_the_turn_and_its_activity() {
        let turn = |state, activity: Option<&str>| Turn {
            id: 1,
            thread: 1,
            state,
            started: None,
            quiet: None,
            steps: Vec::new(),
            preview: None,
            activity: activity.map(str::to_string),
            summary: None,
            failure: None,
            error: None,
        };
        assert_eq!(status_words(&turn(TurnState::Queued, None)), "Waiting");
        assert_eq!(
            status_words(&turn(TurnState::Running, Some("guide"))),
            "Reading how Blank works"
        );
        for activity in ["workspace", "read", "today"] {
            assert_eq!(
                status_words(&turn(TurnState::Running, Some(activity))),
                "Reading your workspace"
            );
        }
        assert_eq!(
            status_words(&turn(TurnState::Running, Some("plan"))),
            "Planning"
        );
        assert_eq!(
            status_words(&turn(TurnState::Running, Some("write"))),
            "Writing"
        );
        assert_eq!(
            status_words(&turn(TurnState::Running, Some("try_change"))),
            "Trying the change"
        );
        assert_eq!(
            status_words(&turn(TurnState::Running, Some("look"))),
            "Looking at the screens"
        );
        for activity in ["propose_change", "propose_rows", "fact"] {
            assert_eq!(
                status_words(&turn(TurnState::Running, Some(activity))),
                "Preparing it for Today"
            );
        }
        for activity in ["file_tools", "file_tool"] {
            assert_eq!(
                status_words(&turn(TurnState::Running, Some(activity))),
                "Working on a file"
            );
        }
        for activity in [None, Some("think"), Some("other")] {
            assert_eq!(
                status_words(&turn(TurnState::Running, activity)),
                "Thinking"
            );
        }
        assert_eq!(status_words(&turn(TurnState::Completed, None)), "Thinking");
    }
}
