//! The writing window that floats at the bottom right over the app.

use blank_protocol::{MailAttachment, MailMessage, MailParty};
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
    /// What a forwarded email takes along with it.
    pub files: Vec<MailAttachment>,
}

/// Whether `party` is the mailbox at `own_address`.
fn is_own(party: &MailParty, own_address: &str) -> bool {
    party.address.eq_ignore_ascii_case(own_address.trim())
}

/// Adds `party` to `list` unless it is the mailbox itself or already there.
fn add_party(list: &mut Vec<MailParty>, party: &MailParty, own_address: &str) {
    if is_own(party, own_address)
        || list
            .iter()
            .any(|there| there.address.eq_ignore_ascii_case(&party.address))
    {
        return;
    }
    list.push(party.clone());
}

/// `subject` with `prefix` in front, unless it already has it.
fn prefixed_subject(subject: &str, prefix: &str) -> String {
    let trimmed = subject.trim_start();
    let head = trimmed.get(..prefix.len()).unwrap_or("");
    if head.eq_ignore_ascii_case(prefix) {
        return subject.to_string();
    }
    if subject.trim().is_empty() {
        return prefix.trim_end().to_string();
    }
    format!("{prefix}{subject}")
}

/// What a reply to `message` starts with, written from `own_address`.
pub fn reply_draft(message: &MailMessage, own_address: &str) -> MailDraft {
    let mut to = Vec::new();
    add_party(&mut to, &message.from, own_address);
    if let Some(party) = message.to.iter().find(|party| !is_own(party, own_address)) {
        add_party(&mut to, party, own_address);
    }
    if to.is_empty() {
        to.push(message.from.clone());
    }
    MailDraft {
        to,
        subject: prefixed_subject(&message.subject, "Re: "),
        reply_to: Some(message.id),
        ..MailDraft::default()
    }
}

/// What a reply to all on `message` starts with, written from `own_address`.
pub fn reply_all_draft(message: &MailMessage, own_address: &str) -> MailDraft {
    let mut to = Vec::new();
    add_party(&mut to, &message.from, own_address);
    for party in &message.to {
        add_party(&mut to, party, own_address);
    }
    let mut cc = Vec::new();
    for party in &message.cc {
        add_party(&mut cc, party, own_address);
        cc.retain(|party| {
            !to.iter()
                .any(|there| there.address.eq_ignore_ascii_case(&party.address))
        });
    }
    if to.is_empty() {
        to.push(message.from.clone());
    }
    MailDraft {
        to,
        cc,
        subject: prefixed_subject(&message.subject, "Re: "),
        reply_to: Some(message.id),
        ..MailDraft::default()
    }
}

/// What a forward of `message` starts with, with its attachments along.
pub fn forward_draft(message: &MailMessage) -> MailDraft {
    MailDraft {
        subject: prefixed_subject(&message.subject, "Fwd: "),
        forward: Some(message.id),
        files: message.attachments.clone(),
        ..MailDraft::default()
    }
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
