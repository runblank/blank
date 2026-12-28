//! The writing window that floats at the bottom right over the app.

#![allow(dead_code, unused_imports)]
use std::path::PathBuf;

use blank_protocol::{
    Failure, MOST_ATTACHMENT_BYTES, MailAttachment, MailMessage, MailOutAttachment, MailParty,
    MailSendOf, MailSent, code,
};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, LongTextInput, LongTextInputEvent, TextInput, TextInputEvent, TextStyles, TooltipExt,
    icons, sizes,
};
use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, Entity, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, IntoElement, KeyBinding, PathPromptOptions, Render, Subscription,
    Window, div, prelude::*, px, svg,
};

use crate::actions::{Dismiss, FormActivate, FormNext, FormPrev};
use crate::cloud_time::{clock_text, full_date_text, local_time};
use crate::store::Store;

/// The width of the writing window.
const WIDTH: f32 = 520.0;
/// The width of the column the labels of the fields sit in.
const LABEL_WIDTH: f32 = 60.0;
/// The shortest height of the body of a letter.
const BODY_MIN_HEIGHT: f32 = 120.0;
/// The most lines the body shows before it scrolls.
const BODY_MAX_LINES: usize = 12;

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
    /// The attachments of a forwarded email: shown by name, not removable.
    pub files: Vec<MailAttachment>,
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

/// Whether `party` is the person whose mailbox this is.
fn is_own(party: &MailParty, own_address: &str) -> bool {
    let own = own_address.trim();
    !own.is_empty() && party.address.trim().eq_ignore_ascii_case(own)
}

/// Adds `party` to `list` unless someone at that address is already there.
fn push_unique(list: &mut Vec<MailParty>, party: &MailParty) {
    let address = party.address.trim();
    if address.is_empty()
        || list
            .iter()
            .any(|other| other.address.trim().eq_ignore_ascii_case(address))
    {
        return;
    }
    list.push(MailParty {
        name: party
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string),
        address: address.to_string(),
    });
}

/// The subject of a reply: one `Re: ` before it.
fn reply_subject(subject: &str) -> String {
    without_prefix(subject, &["re:"])
}

/// The subject of a forward: one `Fwd: ` before it.
fn forward_subject(subject: &str) -> String {
    without_prefix(subject, &["fwd:"])
}

/// Puts one prefix before `subject`, taking away earlier ones of the same kind.
fn without_prefix(subject: &str, prefixes: &[&str]) -> String {
    let label = if prefixes
        .first()
        .is_some_and(|prefix| prefix.starts_with("fwd"))
    {
        "Fwd"
    } else {
        "Re"
    };
    let mut rest = subject.trim_start();
    loop {
        let lowered = rest.to_ascii_lowercase();
        let Some(prefix) = prefixes.iter().find(|prefix| lowered.starts_with(**prefix)) else {
            break;
        };
        rest = rest[prefix.len()..].trim_start();
    }
    format!("{label}: {rest}")
}

/// A person as a forwarded header line shows them.
fn party_text(party: &MailParty) -> String {
    match party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => format!("{name} <{}>", party.address),
        None => party.address.clone(),
    }
}

/// A moment as a forwarded header line shows it.
fn moment_text(unix: i64) -> String {
    let local = local_time(unix, None);
    format!(
        "{} at {}",
        full_date_text(local.day),
        clock_text(local.hour, local.minute)
    )
}

/// A reply to `message`, sent from `own_address`.
pub fn reply_draft(message: &MailMessage, own_address: &str) -> MailDraft {
    let mut to = Vec::new();
    if is_own(&message.from, own_address) {
        for party in &message.to {
            if !is_own(party, own_address) {
                push_unique(&mut to, party);
            }
        }
        if to.is_empty() {
            for party in &message.cc {
                if !is_own(party, own_address) {
                    push_unique(&mut to, party);
                }
            }
        }
    } else {
        push_unique(&mut to, &message.from);
    }
    MailDraft {
        to,
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: reply_subject(&message.subject),
        text: String::new(),
        reply_to: Some(message.id),
        forward: None,
        files: Vec::new(),
    }
}

/// A reply to everyone on `message`, sent from `own_address`.
pub fn reply_all_draft(message: &MailMessage, own_address: &str) -> MailDraft {
    let mut to = Vec::new();
    let mut cc = Vec::new();
    if !is_own(&message.from, own_address) {
        push_unique(&mut to, &message.from);
    }
    for party in &message.to {
        if !is_own(party, own_address) {
            push_unique(&mut to, party);
        }
    }
    for party in &message.cc {
        if is_own(party, own_address)
            || to.iter().any(|other| {
                other
                    .address
                    .trim()
                    .eq_ignore_ascii_case(party.address.trim())
            })
        {
            continue;
        }
        push_unique(&mut cc, party);
    }
    MailDraft {
        to,
        cc,
        bcc: Vec::new(),
        subject: reply_subject(&message.subject),
        text: String::new(),
        reply_to: Some(message.id),
        forward: None,
        files: Vec::new(),
    }
}

/// A forward of `message`, with its words, who wrote it, when and its attachments.
pub fn forward_draft(message: &MailMessage) -> MailDraft {
    let text = format!(
        "From: {}\nDate: {}\nSubject: {}\n\n{}",
        party_text(&message.from),
        moment_text(message.time),
        message.subject,
        message.text
    );
    MailDraft {
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: forward_subject(&message.subject),
        text,
        reply_to: None,
        forward: Some(message.id),
        files: message.attachments.clone(),
    }
}
