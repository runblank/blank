//! One thread with all its emails.

use blank_protocol::MailMessage;
use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, div};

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

/// One thread with all its emails.
pub struct MailThreadView {
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
}

impl MailThreadView {
    /// A thread view that shows nothing yet.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { store: None }
    }

    /// Hands the view the workspace's store, so it can read the thread and its emails.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store);
            cx.notify();
        }
    }

    /// Shows the thread with `_thread` as its id.
    pub fn show(&mut self, _thread: i64, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for MailThreadView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
