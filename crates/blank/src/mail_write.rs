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

/// Which address field an address is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddressField {
    To,
    Cc,
    Bcc,
}

/// One address in a field, and whether it looks right.
struct AddressEntry {
    party: MailParty,
    valid: bool,
    /// The words the small label shows.
    label: String,
}

/// One file the person added to the email.
struct AttachedFile {
    name: String,
    bytes: Vec<u8>,
}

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

/// Makes an address label from a party given in a draft.
fn entry_from_party(party: &MailParty) -> AddressEntry {
    let valid = valid_address(&party.address);
    let name = party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let label = if valid {
        match name {
            Some(name) => name.to_string(),
            None => party.address.clone(),
        }
    } else if let Some(name) = name {
        format!("{name} <{}>", party.address)
    } else {
        party.address.clone()
    };
    AddressEntry {
        party: MailParty {
            name: name.map(str::to_string),
            address: party.address.trim().to_string(),
        },
        valid,
        label,
    }
}

/// Reads one typed address as a label, marking it wrong when it does not look right.
fn entry_from_token(token: &str) -> AddressEntry {
    let raw = token.trim();
    let (name, address) = parse_party(raw);
    let valid = valid_address(&address);
    let label = if valid {
        match &name {
            Some(name) if !name.is_empty() => name.clone(),
            _ => address.clone(),
        }
    } else {
        raw.to_string()
    };
    AddressEntry {
        party: MailParty { name, address },
        valid,
        label,
    }
}

/// Splits `Name <address>` into its name and address.
fn parse_party(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if trimmed.ends_with('>')
        && let Some(open) = trimmed.rfind('<')
    {
        let address = trimmed[open + 1..trimmed.len() - 1].trim().to_string();
        let mut name = trimmed[..open].trim().to_string();
        if name.len() >= 2 && name.starts_with('"') && name.ends_with('"') {
            name = name[1..name.len() - 1].to_string();
        }
        let name = name.trim();
        let name = if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        };
        return (name, address);
    }
    (None, trimmed.to_string())
}

/// Splits typed addresses on commas, semicolons and line breaks, keeping what is still
/// being typed after the last one.
fn split_address_tokens(text: &str) -> (Vec<String>, String) {
    let mut tokens = Vec::new();
    let mut start = 0usize;
    let mut in_quotes = false;
    let mut angles = 0u32;
    for (index, ch) in text.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '<' if !in_quotes => angles += 1,
            '>' if !in_quotes => angles = angles.saturating_sub(1),
            ',' | ';' | '\n' | '\r' if !in_quotes && angles == 0 => {
                let token = text[start..index].trim();
                if !token.is_empty() {
                    tokens.push(token.to_string());
                }
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    let rest = text[start..].trim().to_string();
    (tokens, rest)
}

/// Whether `address` looks like one address that could be written to.
fn valid_address(address: &str) -> bool {
    let address = address.trim();
    if address.is_empty()
        || address.chars().any(|ch| {
            ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | ',' | ';' | '"')
        })
    {
        return false;
    }
    let mut parts = address.split('@');
    let Some(local) = parts.next() else {
        return false;
    };
    let Some(domain) = parts.next() else {
        return false;
    };
    if parts.next().is_some() || local.is_empty() || domain.is_empty() {
        return false;
    }
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return false;
    }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return false;
    }
    domain.contains('.') && domain.split('.').all(|label| !label.is_empty())
}

/// The parties of a field's labels, in order.
fn entry_parties(entries: &[AddressEntry]) -> Vec<MailParty> {
    entries.iter().map(|entry| entry.party.clone()).collect()
}

/// Whether two lists of people name the same people in the same order.
fn same_parties(left: &[MailParty], right: &[MailParty]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| {
            a.address.trim().eq_ignore_ascii_case(b.address.trim())
                && a.name.as_deref().map(str::trim) == b.name.as_deref().map(str::trim)
        })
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

/// A file size in the shortest words that still tell it apart.
fn size_text(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        let value = bytes as f64 / KB as f64;
        if value < 10.0 {
            format!("{value:.1} KB")
        } else {
            format!("{value:.0} KB")
        }
    } else {
        let value = bytes as f64 / MB as f64;
        if value < 10.0 {
            format!("{value:.1} MB")
        } else {
            format!("{value:.0} MB")
        }
    }
}

/// The bytes of `bytes` written as base64.
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(first >> 2) as usize] as char);
        out.push(TABLE[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(third & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_split_by_commas_semicolons_breaks_and_names() {
        let (tokens, rest) = split_address_tokens(
            "Sam Carter <sam@example.com>, bad; \"Doe, Jane\" <jane@example.org>\nnext@example.net",
        );
        assert_eq!(
            tokens,
            vec![
                "Sam Carter <sam@example.com>",
                "bad",
                "\"Doe, Jane\" <jane@example.org>",
            ]
        );
        assert_eq!(rest, "next@example.net");
        let sam = entry_from_token("Sam Carter <sam@example.com>");
        assert!(sam.valid);
        assert_eq!(sam.party.name.as_deref(), Some("Sam Carter"));
        assert_eq!(sam.party.address, "sam@example.com");
        let jane = entry_from_token("\"Doe, Jane\" <jane@example.org>");
        assert!(jane.valid);
        assert_eq!(jane.party.name.as_deref(), Some("Doe, Jane"));
        assert!(!entry_from_token("bad").valid);
        assert!(!valid_address("a@@b.com"));
        assert!(!valid_address("a@b"));
    }
}
