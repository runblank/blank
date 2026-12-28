//! The mail screen: the thread list on the left and the open thread on the right.

use blank_protocol::Mailbox;
use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, div, prelude::*};

use crate::mail_thread::MailThreadView;
use crate::mail_write::MailDraft;
use crate::store::Store;

/// The width of the thread list on the left of the mail screen.
pub const LIST_WIDTH: f32 = 340.0;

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
}

impl MailView {
    /// A mail screen that shows nothing yet.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let thread = cx.new(MailThreadView::new);
        Self {
            thread,
            store: None,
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
    pub fn show(&mut self, _mailbox: Mailbox, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for MailView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().child(self.thread.clone())
    }
}
