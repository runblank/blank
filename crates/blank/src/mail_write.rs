//! The writing window that floats at the bottom right over the app.

use blank_protocol::MailParty;
use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, div};

use crate::store::Store;

/// What is already filled in when the writing window opens. Every part may be empty.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MailDraft {
    /// Who it goes to.
    pub to: Vec<MailParty>,
    /// Who is copied.
    pub cc: Vec<MailParty>,
    /// Who is copied without the others seeing.
    pub bcc: Vec<MailParty>,
    /// The subject line.
    pub subject: String,
    /// The words of the email.
    pub text: String,
    /// The email in Blank this one replies to.
    pub reply_to: Option<i64>,
    /// The email in Blank this one forwards.
    pub forward: Option<i64>,
}

/// What the writing window tells the window that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailWriteEvent {
    /// The writing window was closed.
    Closed,
    /// The email was sent, in the thread with this id.
    Sent(i64),
}

impl EventEmitter<MailWriteEvent> for MailWriteView {}

/// The writing window that floats at the bottom right over the app.
pub struct MailWriteView {
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
}

impl MailWriteView {
    /// A writing window that is closed.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self { store: None }
    }

    /// Hands the view the workspace's store, so it can send the email.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store);
            cx.notify();
        }
    }

    /// Opens the writing window with `draft` filled in.
    pub fn open(&mut self, _draft: MailDraft, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for MailWriteView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
