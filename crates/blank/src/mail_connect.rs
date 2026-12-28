//! The connect screen for the person's own mailbox.

use blank_protocol::Mailbox;
use gpui::{Context, Entity, IntoElement, Render, Window, div};

use crate::store::Store;

/// The screen that connects a Gmail or Outlook mailbox.
pub struct MailConnectView {
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
}

impl MailConnectView {
    /// A connect screen that shows nothing yet.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { store: None }
    }

    /// Hands the view the workspace's store, so it can connect the mailbox.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store);
            cx.notify();
        }
    }

    /// Shows how the mailbox stands.
    pub fn show(&mut self, _mailbox: Mailbox, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for MailConnectView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
