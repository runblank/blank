//! Mail providers and the plain types they share with Blank. This crate talks to Gmail and
//! Outlook, and knows nothing of the database or of the protocol.

use std::{
    fmt,
    future::Future,
    pin::Pin,
    time::Duration,
};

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

/// One attachment to send: its name and its bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct OutgoingAttachment {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// One email to send, with everything `mail_send` asks and the headers of a reply.
#[derive(Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub to: Vec<Party>,
    pub cc: Vec<Party>,
    pub bcc: Vec<Party>,
    pub subject: String,
    pub text: String,
    pub attachments: Vec<OutgoingAttachment>,
    /// The Message-ID header of this email, in angle brackets.
    pub message_id: String,
    /// The In-Reply-To header of a reply, in angle brackets.
    pub in_reply_to: Option<String>,
    /// The References header of a reply, its identifiers in angle brackets.
    pub references: Option<String>,
}

/// Where the provider put an email that was sent.
#[derive(Clone, PartialEq, Eq)]
pub struct Sent {
    /// The provider's own id for the sent email.
    pub provider_id: String,
    /// The provider's own id for the conversation it is in.
    pub provider_thread_id: String,
}

/// Why a provider could not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The sign-in was refused, so the person must connect again.
    Refused,
    /// The provider could not be reached; trying again later may work.
    Unreachable,
    /// The place a fetch was to go on from is too old; fetch again from no place.
    PlaceTooOld,
    /// Something else, in words for Blank's own log and never for a person.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("the provider refused the sign-in"),
            Self::Unreachable => f.write_str("the provider could not be reached"),
            Self::PlaceTooOld => f.write_str("the place is too old"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for Error {}

/// A future a provider returns, so that a provider of either kind can be kept in a box.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What one provider of mailboxes does for one person's mailbox.
pub trait Provider: Send + Sync {
    /// Checks that the sign-in works now.
    fn check(&self) -> BoxFuture<'_, Result<(), Error>>;

    /// Gives the next batch of changes from `place`. With no place it starts from the
    /// beginning, the newest emails first.
    fn changes(&self, place: Option<&Place>) -> BoxFuture<'_, Result<Batch, Error>>;

    /// Waits until something in the mailbox may have changed, or `at_most` passes.
    fn wait(&self, at_most: Duration) -> BoxFuture<'_, Result<(), Error>>;

    /// Sends one email and answers the provider's ids for the copy in Sent.
    fn send(&self, email: &Outgoing) -> BoxFuture<'_, Result<Sent, Error>>;

    /// Moves emails with these provider ids to the provider's trash.
    fn trash(&self, ids: &[String]) -> BoxFuture<'_, Result<(), Error>>;

    /// Marks emails with these provider ids read or unread.
    fn mark_read(&self, ids: &[String], read: bool) -> BoxFuture<'_, Result<(), Error>>;

    /// Fetches the bytes of one attachment, from what its fetch place names.
    fn attachment(&self, fetch: &Place) -> BoxFuture<'_, Result<Vec<u8>, Error>>;
}
