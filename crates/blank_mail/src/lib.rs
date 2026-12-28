//! Mail providers and the plain types they share with Blank. This crate talks to Gmail and
//! Outlook, and knows nothing of the database or of the protocol.

use serde::{Deserialize, Serialize};

pub mod gmail;
pub mod outlook;

/// The provider's own opaque place: where a fetch goes on from, or what it needs to fetch
/// one attachment. Providers decide what it holds; everyone else only stores it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Place(pub serde_json::Value);

/// One person on an email: their name, when one was given, and their address in small
/// letters.
#[derive(Clone, PartialEq, Eq)]
pub struct Party {
    pub name: Option<String>,
    pub address: String,
}

impl Party {
    /// A person with the name trimmed, empty as `None`, and the address in small letters.
    pub fn new(name: Option<&str>, address: &str) -> Party {
        Party {
            name: name
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string),
            address: address.trim().to_lowercase(),
        }
    }
}

/// Which folder an email is kept in. Drafts, spam and trash are not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Inbox,
    Sent,
    Archive,
}

/// One attachment of an email: its name, type, size and what the provider needs to fetch
/// its bytes. The bytes themselves are never kept.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub mime_type: String,
    /// The bytes the attachment takes when decoded.
    pub size: u64,
    pub fetch: Place,
}

/// One email as a provider gave it, with everything the email table keeps.
#[derive(Clone, PartialEq, Eq)]
pub struct Email {
    /// The provider's own id for this email.
    pub provider_id: String,
    /// The provider's own id for the conversation it is in.
    pub provider_thread_id: String,
    /// The Message-ID header, in angle brackets.
    pub message_id: Option<String>,
    /// The In-Reply-To header, its identifiers in angle brackets.
    pub in_reply_to: Option<String>,
    /// The References header, its identifiers in angle brackets.
    pub references: Option<String>,
    pub folder: Folder,
    pub from: Party,
    pub to: Vec<Party>,
    pub cc: Vec<Party>,
    pub bcc: Vec<Party>,
    pub subject: String,
    /// The plain text: HTML turned into text when the email has only HTML.
    pub text: String,
    /// When the email was sent or received, in seconds since 1970 (UTC).
    pub time: i64,
    pub read: bool,
    pub attachments: Vec<Attachment>,
}

/// What one call for changes gave: the emails that are new or changed, the provider ids
/// that are gone, where the next call goes on from, whether more waits now, and how many
/// emails there are in all when known. The caller keeps a batch and its place together.
#[derive(Clone, PartialEq, Eq)]
pub struct Batch {
    pub emails: Vec<Email>,
    /// Provider ids of emails that are gone from the folders Blank keeps.
    pub gone: Vec<String>,
    /// Where the next call goes on from.
    pub place: Place,
    /// Whether another batch waits to be read now.
    pub more: bool,
    /// How many emails the mailbox holds in all, when known.
    pub total: Option<u64>,
}
