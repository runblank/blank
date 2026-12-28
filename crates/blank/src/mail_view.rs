//! The mail screen: the thread list on the left and the open thread on the right.

use std::{
    ops::Range,
    time::{SystemTime, UNIX_EPOCH},
};

use blank_protocol::{MailFolder, MailThreadLine, MailThreadPage, MailThreadsOf, Mailbox};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CORNER_CONTROL};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, IntoElement, Render, ScrollEvent,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};

use crate::mail_list_text::{people_line, thread_time};
use crate::mail_thread::MailThreadView;
use crate::mail_write::MailDraft;
use crate::store::Store;

/// The width of the thread list on the left of the mail screen.
pub const LIST_WIDTH: f32 = 340.0;

/// The height of one thread line in the list.
const ROW_HEIGHT: f32 = 77.0;

/// How many threads one page holds.
const PAGE_LIMIT: u32 = 50;

/// How close to the end of the list, in pixels, the next page is asked for.
const LOAD_MORE_PX: f32 = 240.0;

/// What the mail screen tells the window.
pub enum MailViewEvent {
    /// Write an email with what is filled in already.
    Write(MailDraft),
}

impl EventEmitter<MailViewEvent> for MailView {}

/// The whole mail screen: the thread list on the left and the thread on the right.
pub struct MailView {
    /// The thread shown on the right.
    thread: Entity<MailThreadView>,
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
    /// The thread chosen in the list.
    selected: Option<i64>,
    /// Counts list reads so late answers for an older list are ignored.
    generation: u64,
    /// Where the threads are scrolled to.
    scroll: UniformListScrollHandle,
}

impl MailView {
    /// A mail screen that shows nothing yet.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let thread = cx.new(MailThreadView::new);
        Self {
            thread,
            store: None,
            mailbox: None,
            folder: MailFolder::Inbox,
            threads: Vec::new(),
            total: 0,
            loaded: false,
            loading: false,
            selected: None,
            generation: 0,
            scroll: UniformListScrollHandle::new(),
        }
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
            return;
        }
        self.mailbox = Some(mailbox.clone());
        match mailbox {
            Mailbox::Connected { .. } => {
                if self.threads.is_empty() && self.selected.is_none() {
                    self.start_reload(cx);
                } else {
                    cx.notify();
                }
            }
            Mailbox::None => {
                self.generation = self.generation.wrapping_add(1);
                self.threads.clear();
                self.total = 0;
                self.loaded = false;
                self.loading = false;
                self.selected = None;
                self.scroll = UniformListScrollHandle::new();
                cx.notify();
            }
        }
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
                search: String::new(),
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
                search: String::new(),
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

    /// Lists the other folder.
    fn choose_folder(&mut self, folder: MailFolder, cx: &mut Context<Self>) {
        if self.folder == folder {
            return;
        }
        self.folder = folder;
        self.start_reload(cx);
    }

    /// Opens the writing window with an empty email.
    fn write_new(&mut self, cx: &mut Context<Self>) {
        cx.emit(MailViewEvent::Write(MailDraft::default()));
    }

    /// One line of the thread list.
    fn render_row(&self, index: usize, now: i64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.threads.get(index)?;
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
        let inner = div()
            .id(("mail-row", line.id as u64))
            .flex()
            .flex_row()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(10.0))
            .gap(px(8.0))
            .rounded(px(CORNER_CONTROL))
            .when(selected, |this| this.bg(colors.pick))
            .when(!selected, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .when(!selected && !next_selected, |this| {
                this.border_b_1().border_color(colors.line)
            })
            .child(dot)
            .child(text);
        Some(
            div()
                .flex()
                .flex_row()
                .flex_none()
                .h(px(ROW_HEIGHT))
                .px(px(8.0))
                .child(inner)
                .into_any_element(),
        )
    }
}

impl Render for MailView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .pt(px(14.0))
            .pb(px(8.0))
            .pl(px(18.0))
            .pr(px(12.0))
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
                    .icon_only(icons::SEARCH),
            )
            .child(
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.choose_folder(folder, cx);
                    }))
                    .child(label),
            );
        }
        let body: AnyElement = if self.threads.is_empty() {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .into_any_element()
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
        div()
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
                    .border_r_1()
                    .border_color(colors.line)
                    .child(header)
                    .child(tabs)
                    .child(body),
            )
            .child(self.thread.clone())
    }
}
