//! One thread with all its emails.

use std::collections::HashSet;

use blank_protocol::{MailMarkReadOf, MailMessage, MailThreadFound, MailThreadOf, Mailbox};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    Context, Entity, EventEmitter, IntoElement, Render, Subscription, Window, div, prelude::*, px,
};

use crate::store::Store;

/// What the thread view tells whoever shows it.
#[derive(Clone, PartialEq, Eq)]
pub enum MailThreadEvent {
    /// Reply was chosen. Carries the email it is about.
    Reply(Box<MailMessage>),
    /// Reply to all was chosen. Carries the email it is about.
    ReplyAll(Box<MailMessage>),
    /// Forward was chosen. Carries the email it is about.
    Forward(Box<MailMessage>),
    /// The thread was deleted.
    Deleted,
}

impl EventEmitter<MailThreadEvent> for MailThreadView {}

/// One loaded thread as the view keeps it.
struct ShownThread {
    id: i64,
    subject: String,
    messages: Vec<MailMessage>,
}

/// One thread with all its emails.
pub struct MailThreadView {
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
    /// The thread asked to be shown, until its last email has been read.
    thread_id: Option<i64>,
    /// The thread as it was last read from the server.
    thread: Option<ShownThread>,
    /// What the mailbox was when it was last checked.
    seen_mailbox: Option<Mailbox>,
    /// The number of the read that is under way, so an older answer is dropped.
    load_seq: u64,
    /// The thread whose read is under way, when there is one.
    asking: Option<i64>,
    /// The threads whose opening was already told to the server.
    marked_read: HashSet<i64>,
    /// Tells when the workspace's mailbox changed.
    observation: Option<Subscription>,
}

impl MailThreadView {
    /// A thread view that shows nothing yet.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            store: None,
            thread_id: None,
            thread: None,
            seen_mailbox: None,
            load_seq: 0,
            asking: None,
            marked_read: HashSet::new(),
            observation: None,
        }
    }

    /// Hands the view the workspace's store, so it can read the thread and its emails.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store.clone());
            self.seen_mailbox = store.read(cx).mailbox().cloned();
            self.observation = Some(cx.observe(&store, |this, store, cx| {
                let mailbox = store.read(cx).mailbox().cloned();
                if mailbox != this.seen_mailbox {
                    this.seen_mailbox = mailbox;
                    this.mailbox_changed(cx);
                }
            }));
            if let Some(id) = self.thread_id
                && self.thread.is_none()
                && self.asking.is_none()
            {
                self.fetch(id, cx);
            }
            cx.notify();
        }
    }

    /// Shows the thread with `thread` as its id.
    pub fn show(&mut self, thread: i64, cx: &mut Context<Self>) {
        if self.thread_id == Some(thread) && (self.thread.is_some() || self.asking == Some(thread))
        {
            return;
        }
        self.thread_id = Some(thread);
        self.thread = None;
        self.asking = None;
        if self.store.is_some() {
            self.fetch(thread, cx);
        }
        cx.notify();
    }

    /// Reads the thread with `id` from the server.
    fn fetch(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(asked) = store.read(cx).mail_thread(MailThreadOf { thread: id }, cx) else {
            return;
        };
        self.load_seq += 1;
        let seq = self.load_seq;
        self.asking = Some(id);
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| this.thread_loaded(seq, id, result, cx))
                .ok();
        })
        .detach();
    }

    /// Takes the answer for the thread with `id`.
    fn thread_loaded(
        &mut self,
        seq: u64,
        id: i64,
        result: anyhow::Result<MailThreadFound>,
        cx: &mut Context<Self>,
    ) {
        if seq != self.load_seq || self.thread_id != Some(id) {
            return;
        }
        self.asking = None;
        let Ok(found) = result else {
            return;
        };
        if found.messages.iter().any(|message| !message.read)
            && self.marked_read.insert(id)
            && let Some(store) = self.store.clone()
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
        self.thread = Some(ShownThread {
            id,
            subject: found.subject,
            messages: found.messages,
        });
        cx.notify();
    }

    /// Reads the thread again when the mailbox changed, and empties the view when the
    /// mailbox was taken away.
    fn mailbox_changed(&mut self, cx: &mut Context<Self>) {
        match &self.seen_mailbox {
            Some(Mailbox::Connected { .. }) => {
                if let Some(id) = self.thread_id {
                    self.fetch(id, cx);
                }
            }
            Some(Mailbox::None) => {
                self.thread = None;
                self.asking = None;
                self.load_seq += 1;
                cx.notify();
            }
            None => {}
        }
    }
}

impl Render for MailThreadView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let entity = cx.entity_id();
        let subject = self
            .thread
            .as_ref()
            .map(|thread| thread.subject.clone())
            .unwrap_or_default();
        let messages = self
            .thread
            .as_ref()
            .map(|thread| thread.messages.clone())
            .unwrap_or_default();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.bg)
            .text_color(colors.ink)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(54.0))
                    .px(px(26.0))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_title()
                            .text_color(colors.ink)
                            .child(subject),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id(("mail-thread-scroll", entity))
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(26.0))
                            .py(px(16.0))
                            .gap(px(16.0))
                            .children(messages.into_iter().map(|message| {
                                div().text_body().text_color(colors.ink).child(message.text)
                            })),
                    )
                    .child(div().flex_none().w(px(318.0)).h_full()),
            )
    }
}
