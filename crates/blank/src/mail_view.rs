//! The mail screen: the thread list on the left and the open thread on the right.

use std::{
    ops::Range,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use blank_protocol::{
    MailFolder, MailKind, MailMarkReadOf, MailStanding, MailThreadLine, MailThreadPage,
    MailThreadsOf, Mailbox,
};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, EmptyState, TextInput, TextInputEvent, TextStyles, field_box, icons,
    sizes::CORNER_CONTROL,
};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement,
    Render, ScrollEvent, ScrollStrategy, Subscription, Task, UniformListScrollHandle, Window, div,
    point, prelude::*, px, svg, uniform_list,
};

use crate::actions::{Dismiss, MoveDown, MoveUp};
use crate::mail_list_text::{people_line, thread_time};
use crate::mail_thread::{MailThreadEvent, MailThreadView};
use crate::mail_write::{MailDraft, forward_draft, reply_all_draft, reply_draft};
use crate::store::Store;

/// The width of the thread list on the left of the mail screen.
pub const LIST_WIDTH: f32 = 340.0;

/// The height of one thread line in the list.
const ROW_HEIGHT: f32 = 77.0;

/// How many threads one page holds.
const PAGE_LIMIT: u32 = 50;

/// How close to the end of the list, in pixels, the next page is asked for.
const LOAD_MORE_PX: f32 = 240.0;

/// How long after the mailbox last changed its list is read again.
const REFRESH_PAUSE: Duration = Duration::from_millis(300);

/// How long after the last search key the search runs.
const SEARCH_PAUSE: Duration = Duration::from_millis(250);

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
        }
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
            self.store = Some(store);
            cx.notify();
        }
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
                self.total = 0;
                self.loaded = false;
                self.loading = false;
                self.refresh_task = None;
                self.refresh_wanted = false;
                self.selected = None;
                self.search_open = false;
                self.query.clear();
                self.search_debounce = None;
                if let Some(input) = self.search_input.clone() {
                    input.update(cx, |input, cx| input.clear(cx));
                }
                self.scroll = UniformListScrollHandle::new();
                cx.notify();
            }
        }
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
            self.threads = page.threads;
            self.total = page.total;
            self.loaded = true;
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

    /// Esc closes the search field first and lets the window close the mail screen
    /// when there is no search.
    fn on_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            self.close_search(window, cx);
            cx.stop_propagation();
        }
    }

    /// Chooses the thread with `id`, marks it read and shows it on the right.
    fn select_thread(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(index) = self.threads.iter().position(|line| line.id == id) else {
            return;
        };
        if self.selected == Some(id) {
            return;
        }
        self.selected = Some(id);
        let was_unread = self.threads.get(index).is_some_and(|line| line.unread);
        if was_unread {
            self.threads[index].unread = false;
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
        self.thread.update(cx, |thread, cx| thread.show(id, cx));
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
        self.select_thread(id, cx);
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
            self.select_thread(next_id, cx);
        } else {
            cx.notify();
        }
    }

    /// One line of the thread list.
    fn render_row(&self, index: usize, now: i64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.threads.get(index)?;
        let id = line.id;
        let colors = cx.theme().colors;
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
        let dot = div()
            .flex_none()
            .w(px(7.0))
            .h(px(7.0))
            .mt(px(15.0))
            .when(line.unread, |this| this.rounded(px(2.0)).bg(colors.main));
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
            .on_click(cx.listener(move |this, _, _, cx| this.select_thread(id, cx)))
            .when(selected, |this| this.bg(colors.pick))
            .when(!selected, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .child(dot)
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
        Some(
            div()
                .flex()
                .flex_row()
                .flex_none()
                .w_full()
                .h(px(ROW_HEIGHT))
                .px(px(8.0))
                .child(inner)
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
        if !self.focus_placed {
            self.focus_placed = true;
            window.focus(&self.focus_handle, cx);
        }
        let colors = cx.theme().colors;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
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
                        .filter_map(|index| this.render_row(index, now, cx))
                        .collect::<Vec<_>>()
                }),
            );
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .pt(px(6.0))
                .child(
                    rows.track_scroll(&self.scroll)
                        .on_scroll(cx.listener(Self::list_scrolled))
                        .flex_1()
                        .min_h_0()
                        .min_w_0(),
                )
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
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(LIST_WIDTH))
                    .min_h_0()
                    .overflow_hidden()
                    .border_r_1()
                    .border_color(colors.line)
                    .child(header)
                    .child(tabs)
                    .when_some(status, |this, line| this.child(line))
                    .child(body),
            )
            .child(self.thread.clone())
    }
}
