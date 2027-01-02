//! The mail screen: the thread list on the left and the open thread on the right.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use blank_protocol::{
    MailBeside, MailFolder, MailKind, MailMarkReadOf, MailReadByAiOf, MailStanding,
    MailThreadFound, MailThreadLine, MailThreadPage, MailThreadsOf, Mailbox,
};
use blank_theme::ActiveTheme;
use blank_ui::motion::{self, Appear, Side};
use blank_ui::{
    Button, EmptyState, TextInput, TextInputEvent, TextStyles, field_box, icons,
    sizes::CORNER_CONTROL,
};
use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, IntoElement, Render, ScrollEvent, ScrollStrategy, SharedString,
    Subscription, Task, UniformListScrollHandle, Window, div, point, prelude::*, px, svg,
    uniform_list,
};

use crate::actions::{Dismiss, MoveDown, MoveUp};
use crate::mail_beside::ai_ready_in;
use crate::mail_list_text::{people_line, thread_time};
use crate::mail_thread::{MailThreadEvent, MailThreadView};
use crate::mail_write::{MailDraft, forward_draft, reply_all_draft, reply_draft};
use crate::store::Store;

/// The width of the thread list on the left of the mail screen.
pub const LIST_WIDTH: f32 = 340.0;
/// How narrow the list gets where the letter beside it has less than [`LETTER_WIDTH`].
const LIST_LEAST: f32 = 264.0;
const LETTER_WIDTH: f32 = 400.0;

/// The height of one thread line in the list.
const ROW_HEIGHT: f32 = 77.0;

/// How many threads one page holds.
const PAGE_LIMIT: u32 = 50;

/// What the thread rows are doing in the shared glide space.
#[derive(Default)]
struct MailMotion {
    /// The space rows glide in.
    space: motion::GlideSpace,
    /// Threads that just arrived, by id, and when they did.
    entering: HashMap<i64, Instant>,
    /// Threads marked read just now, and when, so their mark can fade.
    read_at: HashMap<i64, Instant>,
    /// Whether the next drawing puts every row straight at its place.
    snap_next: bool,
}

impl MailMotion {
    /// Forgets what the rows were doing and stands the next drawing still.
    fn stand(&mut self) {
        self.entering.clear();
        self.read_at.clear();
        self.snap_next = true;
    }
}

/// How close to the end of the list, in pixels, the next page is asked for.
const LOAD_MORE_PX: f32 = 240.0;

/// How long after the mailbox last changed its list is read again.
const REFRESH_PAUSE: Duration = Duration::from_millis(300);

/// How long after the last search key the search runs.
const SEARCH_PAUSE: Duration = Duration::from_millis(250);

/// How many threads one ticked batch may ask the AI to read.
const MOST_TICKS: usize = 100;

/// How long the words that the AI is reading a ticked batch stay above the list.
const READING_TOLD_FOR: Duration = Duration::from_secs(3);

/// What the mail screen tells the window.
pub enum MailViewEvent {
    /// Write an email with what is filled in already.
    Write(MailDraft),
    /// Show the connect screen, because the mailbox no longer lets Blank in.
    ConnectAgain,
}

impl EventEmitter<MailViewEvent> for MailView {}

/// The whole mail screen: the thread list on the left and the thread on the right.
pub struct MailView {
    /// The thread shown on the right.
    thread: Entity<MailThreadView>,
    /// Listens to the open thread for replies, forwards and its deletion.
    _thread_events: Subscription,
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
    /// The mailbox as the window last said.
    mailbox: Option<Mailbox>,
    /// The folder listed now.
    folder: MailFolder,
    /// The threads read so far, in the order they show.
    threads: Vec<MailThreadLine>,
    /// What the rows are doing in the shared glide space.
    mail_motion: MailMotion,
    /// How many threads the whole list holds.
    total: u64,
    /// Whether the first page has been read.
    loaded: bool,
    /// Whether a page is being read now.
    loading: bool,
    /// The wait before the list is read again after the mailbox changed.
    refresh_task: Option<Task<()>>,
    /// Whether the list still needs reading again once the page under way lands.
    refresh_wanted: bool,
    /// The thread chosen in the list.
    selected: Option<i64>,
    /// Whether the search field is open.
    search_open: bool,
    /// The words the list is searched with now.
    query: String,
    /// The search field.
    search_input: Option<Entity<TextInput>>,
    /// Listens to the search field for what is typed.
    _search_events: Option<Subscription>,
    /// The wait before the typed search runs.
    search_debounce: Option<Task<()>>,
    /// Counts list reads so late answers for an older list are ignored.
    generation: u64,
    /// Where the threads are scrolled to.
    scroll: UniformListScrollHandle,
    /// The keyboard's handle on the list.
    focus_handle: FocusHandle,
    /// Whether the list has been given the keyboard once.
    focus_placed: bool,
    /// The threads ticked in the list.
    ticks: Vec<i64>,
    /// A short line shown in place of the folder tabs after a ticked batch is asked for.
    reading_told: Option<String>,
    /// Counts the short lines so an older timer leaves a newer one alone.
    reading_told_seq: u64,
    /// The wait that puts the folder tabs back after a short line.
    reading_told_task: Option<Task<()>>,
    /// The thread to open once the list has been read, when Today asked for it.
    pending_thread: Option<i64>,
    /// Whether the AI is ready when a picture shows the screen without a store.
    preview_ai_ready: Option<bool>,
    /// The store's count of mailbox news as last seen.
    seen_heard: u64,
    /// Tells when the store changes in a way the list follows.
    store_observation: Option<Subscription>,
    /// The time words in the list, as last drawn.
    clock_key: Option<String>,
    /// The timer that checks whether those words have changed.
    _clock: Option<Task<()>>,
}

impl MailView {
    /// A mail screen that shows nothing yet.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let thread = cx.new(MailThreadView::new);
        let thread_events = cx.subscribe(&thread, |this, _, event: &MailThreadEvent, cx| {
            this.thread_event(event, cx);
        });
        Self {
            thread,
            _thread_events: thread_events,
            store: None,
            mailbox: None,
            folder: MailFolder::Inbox,
            threads: Vec::new(),
            mail_motion: MailMotion::default(),
            total: 0,
            loaded: false,
            loading: false,
            refresh_task: None,
            refresh_wanted: false,
            selected: None,
            search_open: false,
            query: String::new(),
            search_input: None,
            _search_events: None,
            search_debounce: None,
            generation: 0,
            scroll: UniformListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            focus_placed: false,
            ticks: Vec::new(),
            reading_told: None,
            reading_told_seq: 0,
            reading_told_task: None,
            pending_thread: None,
            preview_ai_ready: None,
            seen_heard: 0,
            store_observation: None,
            clock_key: None,
            _clock: None,
        }
    }

    /// The time words in the rows now.
    fn time_key(&self, now: i64) -> String {
        let mut key = String::new();
        for line in &self.threads {
            key.push_str(&thread_time(line.time, now));
            key.push('\n');
        }
        key
    }

    /// Checks the time words in the list at each new minute, and draws again only when
    /// one of them changes.
    fn watch_clock(&mut self, key: String, cx: &mut Context<Self>) {
        if key.is_empty() {
            self.clock_key = None;
            self._clock = None;
            return;
        }
        self.clock_key = Some(key);
        if self._clock.is_some() {
            return;
        }
        self._clock = Some(cx.spawn(async move |this, cx| {
            loop {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis() as u64)
                    .unwrap_or(0);
                let wait = 60_000u64.saturating_sub(now % 60_000).max(1);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
                let alive = this
                    .update(cx, |view, cx| {
                        let now = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|elapsed| elapsed.as_secs() as i64)
                            .unwrap_or(0);
                        let key = view.time_key(now);
                        if view.clock_key.as_ref() != Some(&key) {
                            view.clock_key = Some(key);
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        }));
    }

    /// Shows a mailbox and its threads as they are, for pictures without a server.
    pub fn show_for_scene(
        &mut self,
        mailbox: Mailbox,
        folder: MailFolder,
        threads: Vec<MailThreadLine>,
        total: u64,
        selected: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        self.mailbox = Some(mailbox);
        self.folder = folder;
        self.threads = threads;
        self.mail_motion.stand();
        self.total = total;
        self.loaded = true;
        self.loading = false;
        self.generation = self.generation.wrapping_add(1);
        self.selected = selected;
        self.scroll = UniformListScrollHandle::new();
        if let Some(id) = selected {
            self.thread.update(cx, |thread, cx| thread.show(id, cx));
        }
        cx.notify();
    }

    /// Hands the view the workspace's store, so it can read and change the mailbox.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.thread
                .update(cx, |thread, cx| thread.set_store(store.clone(), cx));
            self.store = Some(store.clone());
            self.seen_heard = store.read(cx).mail_heard();
            self.store_observation = Some(cx.observe(&store, |this, store, cx| {
                let heard = store.read(cx).mail_heard();
                if heard != this.seen_heard {
                    this.seen_heard = heard;
                    if this.loaded {
                        this.schedule_refresh(cx);
                    }
                }
                if !this.ai_ready(cx) {
                    this.ticks.clear();
                }
                cx.notify();
            }));
            cx.notify();
        }
    }

    /// Whether the person may ask the AI and has one ready, so threads can be ticked.
    fn ai_ready(&self, cx: &App) -> bool {
        if let Some(ready) = self.preview_ai_ready {
            return ready;
        }
        self.store
            .as_ref()
            .is_some_and(|store| ai_ready_in(store.read(cx)))
    }

    /// Shows a thread without a server, for pictures of the screen.
    pub fn preview_thread(&mut self, found: MailThreadFound, cx: &mut Context<Self>) {
        let mailbox = self.mailbox.clone().unwrap_or(Mailbox::None);
        self.thread
            .update(cx, |thread, cx| thread.preview(found, mailbox, cx));
        cx.notify();
    }

    /// Shows what stands beside a previewed thread, for pictures of the screen.
    pub fn preview_beside(&mut self, beside: MailBeside, ai_ready: bool, cx: &mut Context<Self>) {
        self.thread
            .update(cx, |thread, cx| thread.preview_beside(beside, ai_ready, cx));
        cx.notify();
    }

    /// Shows threads ticked without a store, for pictures of the screen.
    pub fn preview_ticks(&mut self, ids: &[i64], ai_ready: bool, cx: &mut Context<Self>) {
        self.preview_ai_ready = Some(ai_ready);
        self.ticks = ids.to_vec();
        cx.notify();
    }

    /// Shows how the mailbox stands.
    pub fn show(&mut self, mailbox: Mailbox, cx: &mut Context<Self>) {
        if self.mailbox.as_ref() == Some(&mailbox) {
            if matches!(&mailbox, Mailbox::Connected { .. })
                && !self.loaded
                && !self.loading
                && self.store.is_some()
            {
                self.start_reload(cx);
            }
            return;
        }
        self.mailbox = Some(mailbox.clone());
        match mailbox {
            Mailbox::Connected { .. } => {
                if !self.loaded && !self.loading {
                    self.start_reload(cx);
                } else {
                    self.schedule_refresh(cx);
                    cx.notify();
                }
            }
            Mailbox::None => {
                self.generation = self.generation.wrapping_add(1);
                self.threads.clear();
                self.mail_motion.stand();
                self.total = 0;
                self.loaded = false;
                self.loading = false;
                self.refresh_task = None;
                self.refresh_wanted = false;
                self.selected = None;
                self.search_open = false;
                self.query.clear();
                self.search_debounce = None;
                self.ticks.clear();
                self.pending_thread = None;
                self.clear_reading_told(cx);
                if let Some(input) = self.search_input.clone() {
                    input.update(cx, |input, cx| input.clear(cx));
                }
                self.scroll = UniformListScrollHandle::new();
                cx.notify();
            }
        }
    }

    /// Opens one thread in `folder`, choosing it in the list when it is there.
    pub fn open_thread_in(&mut self, thread: i64, folder: MailFolder, cx: &mut Context<Self>) {
        let leaving_search = self.search_open || !self.query.is_empty();
        if leaving_search {
            self.search_open = false;
            self.search_debounce = None;
            self.query.clear();
            if let Some(input) = self.search_input.clone() {
                input.update(cx, |input, cx| input.clear(cx));
            }
        }
        let changed_folder = self.folder != folder;
        self.folder = folder;
        self.selected = Some(thread);
        self.thread.update(cx, |view, cx| view.show(thread, cx));
        if changed_folder || leaving_search || (!self.loaded && !self.loading) {
            self.start_reload(cx);
            self.selected = Some(thread);
        }
        cx.notify();
    }

    /// Reads the list again after a pause, so a run of notices asks once.
    fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        if self.refresh_task.is_some() {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH_PAUSE).await;
            this.update(cx, |this, cx| {
                this.refresh_task = None;
                this.start_refresh(cx);
            })
            .ok();
        });
        self.refresh_task = Some(task);
    }

    /// Reads the threads read so far again, keeping the chosen thread and its place.
    fn start_refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            self.refresh_wanted = true;
            return;
        }
        if !self.loaded || self.store.is_none() {
            return;
        }
        let limit = u32::try_from(self.threads.len().max(PAGE_LIMIT as usize)).unwrap_or(u32::MAX);
        let Some(store) = self.store.clone() else {
            return;
        };
        let asked = store.read(cx).mail_threads(
            MailThreadsOf {
                folder: self.folder,
                search: self.query.clone(),
                offset: 0,
                limit,
            },
            cx,
        );
        let Some(task) = asked else {
            return;
        };
        self.loading = true;
        self.refresh_wanted = false;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.refresh_page(generation, result, cx))
                .ok();
        })
        .detach();
    }

    /// Replaces the list with a fresh read, anchored to the thread that was at the
    /// top of the view before. A list at its very top stays there and shows what is new.
    fn refresh_page(
        &mut self,
        generation: u64,
        result: anyhow::Result<MailThreadPage>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        if let Ok(page) = result {
            let base = self.scroll.0.borrow().base_handle.clone();
            let scrolled = -f32::from(base.offset().y);
            let anchor_index = (scrolled / ROW_HEIGHT).floor().max(0.0) as usize;
            let within = scrolled - anchor_index as f32 * ROW_HEIGHT;
            let anchor_id = self.threads.get(anchor_index).map(|line| line.id);
            let old_selected = self.selected;
            let old_selected_index =
                old_selected.and_then(|id| self.threads.iter().position(|line| line.id == id));
            let previous: Vec<(i64, bool)> = self
                .threads
                .iter()
                .map(|line| (line.id, line.unread))
                .collect();
            self.threads = page.threads;
            self.total = page.total;
            self.loaded = true;
            if self.query.is_empty() && !previous.is_empty() && !self.threads.is_empty() {
                let now = cx.background_executor().now();
                let old_ids: HashSet<i64> = previous.iter().map(|(id, _)| *id).collect();
                let new_ids: HashSet<i64> = self.threads.iter().map(|line| line.id).collect();
                let added: Vec<i64> = new_ids
                    .iter()
                    .copied()
                    .filter(|id| !old_ids.contains(id))
                    .collect();
                let removed = old_ids.iter().filter(|id| !new_ids.contains(id)).count();
                let sight = previous.len().max(self.threads.len());
                if sight >= 2 && (added.len() + removed) * 2 > sight {
                    self.mail_motion.stand();
                } else {
                    self.mail_motion
                        .entering
                        .retain(|id, _| new_ids.contains(id));
                    for id in added {
                        self.mail_motion.entering.insert(id, now);
                    }
                    for (id, was_unread) in &previous {
                        if *was_unread
                            && let Some(line) = self.threads.iter().find(|line| line.id == *id)
                            && !line.unread
                        {
                            self.mail_motion.read_at.entry(*id).or_insert(now);
                        }
                    }
                }
            }
            self.ticks
                .retain(|id| self.threads.iter().any(|line| line.id == *id));
            if self.pending_thread.is_some() {
                self.open_pending(cx);
            }
            if scrolled >= 1.0
                && let Some(anchor_id) = anchor_id
                && let Some(new_index) = self.threads.iter().position(|line| line.id == anchor_id)
            {
                let offset = -(new_index as f32 * ROW_HEIGHT + within);
                base.set_offset(point(px(0.0), px(offset)));
            }
            if let Some(id) = old_selected
                && !self.threads.iter().any(|line| line.id == id)
            {
                self.selected = None;
                let next = old_selected_index.and_then(|index| {
                    if index < self.threads.len() {
                        Some(self.threads[index].id)
                    } else {
                        self.threads.last().map(|line| line.id)
                    }
                });
                if let Some(next_id) = next {
                    self.selected = Some(next_id);
                    self.thread
                        .update(cx, |thread, cx| thread.show(next_id, cx));
                }
            }
        }
        if self.refresh_wanted {
            self.refresh_wanted = false;
            self.start_refresh(cx);
        }
        cx.notify();
    }

    /// Starts the open folder again from its first page.
    fn start_reload(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.threads.clear();
        self.total = 0;
        self.loaded = false;
        self.loading = false;
        self.selected = None;
        self.ticks.clear();
        self.clear_reading_told(cx);
        self.scroll = UniformListScrollHandle::new();
        let Some(store) = self.store.clone() else {
            cx.notify();
            return;
        };
        let asked = store.read(cx).mail_threads(
            MailThreadsOf {
                folder: self.folder,
                search: self.query.clone(),
                offset: 0,
                limit: PAGE_LIMIT,
            },
            cx,
        );
        let Some(task) = asked else {
            cx.notify();
            return;
        };
        self.loading = true;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.first_page(generation, result, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes the first page of the list.
    fn first_page(
        &mut self,
        generation: u64,
        result: anyhow::Result<MailThreadPage>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        self.loaded = true;
        if let Ok(page) = result {
            self.threads = page.threads;
            self.total = page.total;
            self.mail_motion.stand();
        }
        if self.pending_thread.is_some() {
            self.open_pending(cx);
        }
        if self.refresh_wanted {
            self.refresh_wanted = false;
            self.start_refresh(cx);
        }
        cx.notify();
    }

    /// Asks for the next page of the list.
    fn fetch_more(&mut self, cx: &mut Context<Self>) {
        if self.loading || !self.loaded || self.store.is_none() {
            return;
        }
        if self.threads.len() as u64 >= self.total {
            return;
        }
        let Ok(offset) = u32::try_from(self.threads.len()) else {
            return;
        };
        let Some(store) = self.store.clone() else {
            return;
        };
        let asked = store.read(cx).mail_threads(
            MailThreadsOf {
                folder: self.folder,
                search: self.query.clone(),
                offset,
                limit: PAGE_LIMIT,
            },
            cx,
        );
        let Some(task) = asked else {
            return;
        };
        self.loading = true;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.more_page(generation, result, cx))
                .ok();
        })
        .detach();
    }

    /// Adds the next page to the end of the list.
    fn more_page(
        &mut self,
        generation: u64,
        result: anyhow::Result<MailThreadPage>,
        cx: &mut Context<Self>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        if let Ok(page) = result {
            if page.threads.is_empty() {
                self.total = self.threads.len() as u64;
            } else {
                self.threads.extend(page.threads);
                self.total = page.total;
            }
            if self.pending_thread.is_some() {
                self.open_pending(cx);
            }
            if self.refresh_wanted {
                self.refresh_wanted = false;
                self.start_refresh(cx);
            }
            cx.notify();
        }
    }

    /// Asks for the next page when the list is scrolled near its end.
    fn list_scrolled(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || !self.loaded || self.threads.len() as u64 >= self.total {
            return;
        }
        let delta = event.delta.pixel_delta(window.line_height()).y;
        let base = self.scroll.0.borrow().base_handle.clone();
        let offset = base.offset().y;
        let max = base.max_offset().y;
        let near_end = max + offset <= px(LOAD_MORE_PX);
        let will_be_near_end = max + offset + delta <= px(LOAD_MORE_PX);
        if max > px(0.0) && (near_end || will_be_near_end) {
            self.fetch_more(cx);
        }
    }

    /// Lists the other folder, leaving any search.
    fn choose_folder(&mut self, folder: MailFolder, window: &mut Window, cx: &mut Context<Self>) {
        let leaving_search = self.search_open || !self.query.is_empty();
        if !leaving_search && self.folder == folder {
            return;
        }
        if leaving_search {
            self.search_open = false;
            self.search_debounce = None;
            self.query.clear();
            if let Some(input) = self.search_input.clone() {
                input.update(cx, |input, cx| input.clear(cx));
            }
        }
        self.folder = folder;
        window.focus(&self.focus_handle, cx);
        self.start_reload(cx);
    }

    /// Opens the writing window with an empty email.
    fn write_new(&mut self, cx: &mut Context<Self>) {
        cx.emit(MailViewEvent::Write(MailDraft::default()));
    }

    /// Shows the connect screen again so the person can connect their mailbox.
    fn connect_again(&mut self, cx: &mut Context<Self>) {
        cx.emit(MailViewEvent::ConnectAgain);
    }

    /// The quiet line above the list about how the mailbox stands.
    fn status_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors;
        let Some(Mailbox::Connected { kind, standing, .. }) = &self.mailbox else {
            return None;
        };
        let name = kind_word(*kind);
        let line = match standing {
            MailStanding::Fetching { fetched, total } => {
                let words = match total {
                    Some(total) => {
                        format!(
                            "Getting your email, {} of {}",
                            grouped(*fetched),
                            grouped(*total)
                        )
                    }
                    // Nothing is counted yet, though the list may hold earlier emails.
                    None if *fetched == 0 => "Getting your email".to_string(),
                    None => format!("Getting your email, {} so far", grouped(*fetched)),
                };
                div()
                    .flex_none()
                    .px(px(18.0))
                    .py(px(8.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child(words)
            }
            MailStanding::Offline => div()
                .flex_none()
                .px(px(18.0))
                .py(px(8.0))
                .text_meta()
                .text_color(colors.soft)
                .child(format!("Can't reach {name}. Trying again.")),
            MailStanding::Refused => div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(18.0))
                .py(px(6.0))
                .text_meta()
                .text_color(colors.soft)
                .child(format!("{name} needs you to connect again."))
                .child(
                    Button::new("mail-connect-again", "Connect")
                        .plain()
                        .on_click(cx.listener(|this, _, _, cx| this.connect_again(cx))),
                ),
            MailStanding::Connected => return None,
        };
        Some(line.into_any_element())
    }

    /// The search field, made the first time it is shown.
    fn ensure_search_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(input) = &self.search_input {
            return input.clone();
        }
        let input = cx.new(|cx| TextInput::new(window, cx).with_placeholder("Search email"));
        let events = cx.subscribe(&input, |this, input, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed) {
                this.search_typed(input, cx);
            }
        });
        self.search_input = Some(input.clone());
        self._search_events = Some(events);
        input
    }

    /// Waits a moment after a key is typed and then searches.
    fn search_typed(&mut self, input: Entity<TextInput>, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_PAUSE).await;
            this.update(cx, |this, cx| {
                this.search_debounce = None;
                if !this.search_open {
                    return;
                }
                let text = input.read(cx).text().trim().to_string();
                if text != this.query {
                    this.query = text;
                    this.start_reload(cx);
                }
            })
            .ok();
        });
        self.search_debounce = Some(task);
    }

    /// Opens the search field with the keyboard in it.
    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            return;
        }
        self.search_open = true;
        self.ticks.clear();
        let input = self.ensure_search_input(window, cx);
        input.update(cx, |input, cx| input.clear(cx));
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Closes the search field and asks the folder's threads again when it filtered.
    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_query = !self.query.is_empty();
        self.search_open = false;
        self.search_debounce = None;
        self.query.clear();
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |input, cx| input.clear(cx));
        }
        window.focus(&self.focus_handle, cx);
        if had_query {
            self.start_reload(cx);
        } else {
            cx.notify();
        }
    }

    /// Esc closes the search field, then takes the ticks away, and lets the window close
    /// the mail screen when there is neither.
    fn on_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            self.close_search(window, cx);
            cx.stop_propagation();
        } else if !self.ticks.is_empty() {
            self.ticks.clear();
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// Opens the thread the window asked for, reading the list first when it is not read.
    pub fn open_thread(&mut self, thread: i64, cx: &mut Context<Self>) {
        self.pending_thread = Some(thread);
        if self.loaded {
            self.open_pending(cx);
        } else if matches!(&self.mailbox, Some(Mailbox::Connected { .. })) && !self.loading {
            self.start_reload(cx);
        }
        cx.notify();
    }

    /// Shows the thread that was waiting to be opened.
    fn open_pending(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.pending_thread.take() else {
            return;
        };
        if let Some(index) = self.threads.iter().position(|line| line.id == id) {
            if self.selected == Some(id) {
                self.thread.update(cx, |thread, cx| thread.show(id, cx));
            } else {
                self.select_thread(id, false, cx);
            }
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        } else {
            self.selected = Some(id);
            self.thread.update(cx, |thread, cx| thread.show(id, cx));
        }
    }

    /// Ticks or unticks one thread, up to the batch's limit.
    fn toggle_tick(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.ai_ready(cx) {
            return;
        }
        if let Some(index) = self.ticks.iter().position(|tick| *tick == id) {
            self.ticks.remove(index);
            cx.notify();
        } else if self.ticks.len() < MOST_TICKS {
            self.ticks.push(id);
            cx.notify();
        }
    }

    /// Clears a short line above the list and stops its wait.
    fn clear_reading_told(&mut self, _cx: &mut Context<Self>) {
        self.reading_told = None;
        self.reading_told_task = None;
        self.reading_told_seq = self.reading_told_seq.wrapping_add(1);
    }

    /// Shows a short line in place of the folder tabs for a moment.
    fn say_reading_told(&mut self, words: &str, cx: &mut Context<Self>) {
        self.reading_told = Some(words.to_string());
        self.reading_told_seq = self.reading_told_seq.wrapping_add(1);
        let seq = self.reading_told_seq;
        self.reading_told_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READING_TOLD_FOR).await;
            this.update(cx, |this, cx| {
                if this.reading_told_seq == seq {
                    this.reading_told = None;
                    this.reading_told_task = None;
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Asks the AI to read every ticked thread and clears the ticks.
    fn read_ticked(&mut self, cx: &mut Context<Self>) {
        if self.ticks.is_empty() || !self.ai_ready(cx) {
            return;
        }
        let mut ids = Vec::new();
        for line in &self.threads {
            if self.ticks.contains(&line.id) {
                ids.push(line.id);
            }
        }
        for id in &self.ticks {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
        let count = ids.len();
        self.ticks.clear();
        let words = if count == 1 {
            "Your AI is reading it."
        } else {
            "Your AI is reading them."
        };
        self.say_reading_told(words, cx);
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(task) = store.read(cx).mail_read_by_ai(
            MailReadByAiOf {
                threads: ids,
                add: None,
            },
            cx,
        ) else {
            self.say_reading_told("That didn't work. Try again.", cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            if result.is_err() {
                this.update(cx, |this, cx| {
                    this.say_reading_told("That didn't work. Try again.", cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Chooses the thread with `id`, marks it read and shows it on the right.
    fn select_thread(&mut self, id: i64, clicked: bool, cx: &mut Context<Self>) {
        let Some(index) = self.threads.iter().position(|line| line.id == id) else {
            return;
        };
        if self.selected == Some(id) {
            return;
        }
        let old_index = self
            .selected
            .and_then(|old| self.threads.iter().position(|line| line.id == old));
        self.selected = Some(id);
        let was_unread = self.threads.get(index).is_some_and(|line| line.unread);
        if was_unread {
            self.threads[index].unread = false;
            self.mail_motion
                .read_at
                .insert(id, cx.background_executor().now());
            if let Some(store) = self.store.clone()
                && let Some(task) = store.read(cx).mail_mark_read(
                    MailMarkReadOf {
                        threads: vec![id],
                        read: true,
                    },
                    cx,
                )
            {
                cx.spawn(async move |_this, _cx| {
                    let _ = task.await;
                })
                .detach();
            }
        }
        let from = if old_index.is_some_and(|old| index < old) {
            Side::Left
        } else {
            Side::Right
        };
        self.thread
            .update(cx, |thread, cx| thread.show_from(id, from, clicked, cx));
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        if index + 5 >= self.threads.len() {
            self.fetch_more(cx);
        }
        cx.notify();
    }

    /// The index of the first thread at the top of the list.
    fn top_visible_index(&self) -> usize {
        let base = &self.scroll.0.borrow().base_handle;
        let scrolled = -f32::from(base.offset().y);
        (scrolled / ROW_HEIGHT).floor().max(0.0) as usize
    }

    /// Moves the choice `by` threads down, or up when it is negative. The first press
    /// puts it on the first thread in view.
    fn move_cursor(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.threads.is_empty() {
            return;
        }
        let current = self
            .selected
            .and_then(|id| self.threads.iter().position(|line| line.id == id));
        let index = match current {
            Some(index) => index
                .saturating_add_signed(by)
                .min(self.threads.len().saturating_sub(1)),
            None => self
                .top_visible_index()
                .min(self.threads.len().saturating_sub(1)),
        };
        let id = self.threads[index].id;
        if self.selected == Some(id) {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            return;
        }
        self.select_thread(id, false, cx);
    }

    /// Down moves the choice to the next thread.
    fn on_move_down(&mut self, _: &MoveDown, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(1, cx);
        cx.stop_propagation();
    }

    /// Up moves the choice to the thread above.
    fn on_move_up(&mut self, _: &MoveUp, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(-1, cx);
        cx.stop_propagation();
    }

    /// Passes what the open thread asks to write, and picks the next thread when it is
    /// deleted.
    fn thread_event(&mut self, event: &MailThreadEvent, cx: &mut Context<Self>) {
        let own = match &self.mailbox {
            Some(Mailbox::Connected { address, .. }) => address.clone(),
            _ => String::new(),
        };
        match event {
            MailThreadEvent::Reply(message) => {
                let draft = reply_draft(message, &own);
                cx.emit(MailViewEvent::Write(draft));
            }
            MailThreadEvent::ReplyAll(message) => {
                let draft = reply_all_draft(message, &own);
                cx.emit(MailViewEvent::Write(draft));
            }
            MailThreadEvent::Forward(message) => {
                let draft = forward_draft(message);
                cx.emit(MailViewEvent::Write(draft));
            }
            MailThreadEvent::Deleted => self.thread_deleted(cx),
        }
    }

    /// Takes the deleted thread out of the list and chooses the next one down.
    fn thread_deleted(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else {
            return;
        };
        let Some(index) = self.threads.iter().position(|line| line.id == id) else {
            return;
        };
        self.threads.remove(index);
        self.total = self.total.saturating_sub(1);
        self.selected = None;
        let next = if index < self.threads.len() {
            Some(index)
        } else if index > 0 {
            Some(index - 1)
        } else {
            None
        };
        if let Some(next_index) = next {
            let next_id = self.threads[next_index].id;
            self.select_thread(next_id, false, cx);
        } else {
            cx.notify();
        }
    }

    /// One line of the thread list.
    fn render_row(
        &self,
        index: usize,
        now: i64,
        snap: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let line = self.threads.get(index)?;
        let id = line.id;
        let colors = cx.theme().colors;
        let fading_mark = !line.unread
            && self
                .mail_motion
                .read_at
                .get(&id)
                .is_some_and(|at| at.elapsed() < motion::CLOSE);
        let show_mark = line.unread || fading_mark;
        let selected = self.selected == Some(line.id);
        let next_selected = self
            .threads
            .get(index + 1)
            .is_some_and(|next| self.selected == Some(next.id));
        let own = match &self.mailbox {
            Some(Mailbox::Connected { address, .. }) => address.as_str(),
            _ => "",
        };
        let who = people_line(line, own);
        let time = thread_time(line.time, now);
        let subject = line.subject.clone();
        let preview = line.preview.clone();
        let name_weight = if line.unread {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        };
        let subject_weight = if line.unread {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        };
        let eligible = self.ai_ready(cx);
        let ticked = self.ticks.contains(&line.id);
        let boxes_all = eligible && !self.ticks.is_empty();
        let at_limit = self.ticks.len() >= MOST_TICKS;
        let group = SharedString::from(format!("mail-row-group-{id}"));
        let mut slot = div()
            .relative()
            .flex_none()
            .w(px(15.0))
            .h(px(15.0))
            .mt(px(11.0));
        if eligible {
            if show_mark && !boxes_all {
                let dot = div().w(px(7.0)).h(px(7.0)).rounded(px(2.0)).bg(colors.main);
                let dot: AnyElement = if line.unread {
                    dot.group_hover(group.clone(), |style| style.opacity(0.0))
                        .into_any_element()
                } else {
                    dot.with_animation(
                        ("mail-unread-fade", id as u64),
                        Animation::new(motion::CLOSE),
                        |el, delta| el.opacity(1.0 - delta),
                    )
                    .into_any_element()
                };
                slot = slot.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(15.0))
                        .child(dot),
                );
            }
            let mut mark = div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(15.0))
                .rounded(px(4.0))
                .border_1();
            if ticked {
                mark = mark.border_color(colors.main).bg(colors.main).child(
                    svg()
                        .data(icons::CHECK)
                        .flex_none()
                        .size(px(15.0))
                        .text_color(colors.on_main),
                );
            } else if boxes_all && at_limit {
                mark = mark.border_color(colors.off_line).bg(colors.field);
            } else {
                mark = mark.border_color(colors.mark).bg(colors.field);
            }
            let mut box_wrap = div()
                .id(("mail-tick", id as u64))
                .absolute()
                .left_0()
                .top_0()
                .flex()
                .size(px(15.0))
                .when(boxes_all, |this| this.opacity(1.0))
                .when(!boxes_all, |this| {
                    this.opacity(0.0)
                        .group_hover(group.clone(), |style| style.opacity(1.0))
                });
            if ticked || !at_limit {
                box_wrap =
                    box_wrap
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_tick(id, cx);
                        }));
            }
            slot = slot.child(box_wrap.child(mark));
        } else {
            slot = slot
                .flex()
                .items_center()
                .justify_center()
                .child(div().when(show_mark, |this| {
                    let dot = div().w(px(7.0)).h(px(7.0)).rounded(px(2.0)).bg(colors.main);
                    if line.unread {
                        this.child(dot)
                    } else {
                        this.child(dot.with_animation(
                            ("mail-unread-fade", id as u64),
                            Animation::new(motion::CLOSE),
                            |el, delta| el.opacity(1.0 - delta),
                        ))
                    }
                }));
        }
        let text = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .justify_center()
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_body()
                            .font_weight(name_weight)
                            .text_color(colors.ink)
                            .child(who),
                    )
                    .child(
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(time),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_body()
                    .font_weight(subject_weight)
                    .text_color(colors.ink)
                    .child(subject),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_body()
                    .text_color(colors.soft)
                    .child(preview),
            );
        let content = div()
            .id(("mail-row", id as u64))
            .group(group.clone())
            .flex()
            .flex_row()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(10.0))
            .gap(px(8.0))
            .rounded(px(CORNER_CONTROL))
            .overflow_hidden()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.select_thread(id, true, cx)))
            .when(selected, |this| this.bg(colors.pick))
            .when(!selected, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .child(slot)
            .child(text);
        let inner = div()
            .flex()
            .flex_row()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(!selected && !next_selected, |this| {
                this.border_b_1().border_color(colors.line)
            })
            .child(content);
        let row = div()
            .flex()
            .flex_row()
            .flex_none()
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(8.0))
            .child(inner);
        let content: AnyElement = if self.mail_motion.entering.contains_key(&id) {
            Appear::new(("mail-row-appear", id as u64), div().child(row))
                .from(Side::Above)
                .distance(8.0)
                .duration(motion::QUICK)
                .into_any_element()
        } else {
            row.into_any_element()
        };
        Some(
            self.mail_motion
                .space
                .glide(("mail-row", id as u64), content)
                .ground(colors.bg)
                .skip(snap)
                .into_any_element(),
        )
    }
}

/// What the provider is called on screen.
fn kind_word(kind: MailKind) -> &'static str {
    match kind {
        MailKind::Gmail => "Gmail",
        MailKind::Outlook => "Outlook",
    }
}

/// A count written the way people write it: 1,284.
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

impl Render for MailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let motion_now = cx.background_executor().now();
        self.mail_motion.entering.retain(|_, at| {
            motion_now.saturating_duration_since(*at) < motion::QUICK + Duration::from_millis(80)
        });
        self.mail_motion.read_at.retain(|_, at| {
            motion_now.saturating_duration_since(*at) < motion::CLOSE + Duration::from_millis(60)
        });
        let snap = std::mem::take(&mut self.mail_motion.snap_next);
        if !self.focus_placed {
            self.focus_placed = true;
            window.focus(&self.focus_handle, cx);
        }
        let colors = cx.theme().colors;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        let clock_key = self.time_key(now);
        self.watch_clock(clock_key, cx);
        let mut header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .pt(px(14.0))
            .pb(px(8.0))
            .pl(px(18.0))
            .pr(px(12.0));
        if self.search_open {
            let input = self.ensure_search_input(window, cx);
            let focused = input.focus_handle(cx).is_focused(window);
            let field = field_box(cx)
                .flex_1()
                .min_w_0()
                .when(focused, |this| this.border_color(colors.focus))
                .child(
                    svg()
                        .data(icons::SEARCH)
                        .flex_none()
                        .size(px(14.0))
                        .text_color(colors.soft),
                )
                .child(input);
            header = header.child(field);
        } else {
            header = header
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_title()
                        .text_color(colors.ink)
                        .child("Email"),
                )
                .child(
                    Button::new("mail-search-open", "")
                        .text()
                        .icon_only(icons::SEARCH)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_search(window, cx);
                        })),
                );
        }
        let header = header.child(
            Button::new("mail-new-email", "New email")
                .plain()
                .icon(icons::SQUARE_PEN)
                .on_click(cx.listener(|this, _, _, cx| this.write_new(cx))),
        );
        let selecting = self.ai_ready(cx) && !self.ticks.is_empty();
        let tabs = if selecting {
            let count = self.ticks.len();
            let label = if count == 1 {
                "Let the AI read this".to_string()
            } else {
                format!("Let the AI read these {count}")
            };
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(18.0))
                .pt(px(3.0))
                .pb(px(8.0))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(1.0))
                        .bg(colors.line),
                )
                .child(
                    div()
                        .text_body()
                        .text_color(colors.ink)
                        .child(format!("{count} selected")),
                )
                .child(
                    Button::new("mail-read-ticked", label)
                        .on_click(cx.listener(|this, _, _, cx| this.read_ticked(cx))),
                )
        } else if let Some(words) = self.reading_told.clone() {
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .px(px(18.0))
                .pt(px(3.0))
                .pb(px(8.0))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(1.0))
                        .bg(colors.line),
                )
                .child(div().text_body().text_color(colors.ink).child(words))
        } else {
            let mut tabs = div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(19.0))
                .px(px(18.0))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(1.0))
                        .bg(colors.line),
                );
            for (index, folder, label) in [
                (0, MailFolder::Inbox, "Inbox"),
                (1, MailFolder::Sent, "Sent"),
            ] {
                let active = self.folder == folder;
                tabs = tabs.child(
                    div()
                        .id(("mail-tab", index as usize))
                        .relative()
                        .flex()
                        .items_center()
                        .pt(px(3.0))
                        .pb(px(8.0))
                        .cursor_pointer()
                        .text_button()
                        .text_color(if active { colors.ink } else { colors.soft })
                        .hover(move |style| style.text_color(colors.ink))
                        .when(active, |this| {
                            this.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .h(px(2.0))
                                    .bg(colors.ink),
                            )
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.choose_folder(folder, window, cx);
                        }))
                        .child(label),
                );
            }
            tabs
        };
        let body: AnyElement = if self.threads.is_empty() {
            if self.loaded {
                let words = if !self.query.is_empty() {
                    "Nothing found."
                } else if self.folder == MailFolder::Sent {
                    "Nothing sent yet."
                } else {
                    "No email yet."
                };
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(EmptyState::new("mail-empty", words).centered())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .into_any_element()
            }
        } else {
            let rows = uniform_list(
                "mail-threads",
                self.threads.len(),
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    range
                        .filter_map(|index| this.render_row(index, now, snap, cx))
                        .collect::<Vec<_>>()
                }),
            );
            let offset = self.scroll.0.borrow().base_handle.offset();
            let listed = rows
                .track_scroll(&self.scroll)
                .on_scroll(cx.listener(Self::list_scrolled))
                .flex_1()
                .min_h_0()
                .min_w_0();
            let framed = self.mail_motion.space.frame(offset, listed);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .pt(px(6.0))
                .child(framed)
                .into_any_element()
        };
        let status = self.status_line(cx);
        div()
            .id("mail-screen")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_move_down))
            .on_action(cx.listener(Self::on_move_up))
            .on_action(cx.listener(Self::on_dismiss))
            .flex()
            .flex_row()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_grow(0.0)
                    .flex_shrink(1000.0)
                    .flex_basis(px(LIST_WIDTH))
                    .min_w(px(LIST_LEAST))
                    .min_h_0()
                    .overflow_hidden()
                    .border_r_1()
                    .border_color(colors.line)
                    .child(header)
                    .child(tabs)
                    .when_some(status, |this, line| this.child(line))
                    .child(body),
            )
            .child(
                div()
                    .flex_grow(1.0)
                    .flex_shrink(1.0)
                    .flex_basis(px(LETTER_WIDTH))
                    .min_w_0()
                    .h_full()
                    .child(self.thread.clone()),
            )
    }
}
