//! The mail screen: the thread list on the left and the open thread on the right.

use blank_protocol::{MailFolder, MailThreadLine, MailThreadPage, MailThreadsOf, Mailbox};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, div, prelude::*, px};

use crate::mail_thread::MailThreadView;
use crate::mail_write::MailDraft;
use crate::store::Store;

/// The width of the thread list on the left of the mail screen.
pub const LIST_WIDTH: f32 = 340.0;

/// How many threads one page holds.
const PAGE_LIMIT: u32 = 50;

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
    /// The thread chosen in the list.
    selected: Option<i64>,
    /// Counts list reads so late answers for an older list are ignored.
    generation: u64,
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
            selected: None,
            generation: 0,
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
                self.selected = None;
                cx.notify();
            }
        }
    }

    /// Starts the open folder again from its first page.
    fn start_reload(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        self.threads.clear();
        self.selected = None;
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
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| this.first_page(generation, result))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes the first page of the list.
    fn first_page(&mut self, generation: u64, result: anyhow::Result<MailThreadPage>) {
        if generation != self.generation {
            return;
        }
        if let Ok(page) = result {
            self.threads = page.threads;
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
}

impl Render for MailView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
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
                    .pt(px(14.0))
                    .pl(px(18.0))
                    .text_title()
                    .text_color(colors.ink)
                    .child("Email"),
            )
            .child(self.thread.clone())
    }
}
