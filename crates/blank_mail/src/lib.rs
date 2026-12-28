//! Mail providers and the plain types they share with Blank. This crate talks to Gmail and
//! Outlook, and knows nothing of the database or of the protocol.

use std::{fmt, future::Future, pin::Pin, time::Duration};

use mail_parser::{AddressList, Mailbox, MessageParser, TextList};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
    /// The name beside the person's own address in `From`, when one was given.
    pub from_name: Option<String>,
    pub subject: String,
    pub text: String,
    pub attachments: Vec<OutgoingAttachment>,
    /// The Message-ID header of this email, in angle brackets.
    pub message_id: String,
    /// The In-Reply-To header of a reply, in angle brackets.
    pub in_reply_to: Option<String>,
    /// The References header of a reply, its identifiers in angle brackets.
    pub references: Option<String>,
    /// The provider's own id of the email this one replies to.
    pub reply_to: Option<String>,
}

/// Where the provider put an email that was sent.
#[derive(Clone, PartialEq, Eq)]
pub struct Sent {
    /// The provider's own id for the sent email.
    pub provider_id: String,
    /// The provider's own id for the conversation it is in.
    pub provider_thread_id: String,
}

/// How many of its newest emails a mailbox starts with. An older one comes along only when
/// it is in the same conversation as an email Blank gets.
pub const NEWEST: usize = 100;

/// Why a provider could not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The sign-in was refused, so the person must connect again.
    Refused,
    /// The provider could not be reached; trying again later may work.
    Unreachable,
    /// The place a fetch was to go on from is too old; fetch again from no place.
    PlaceTooOld,
    /// The email may have been sent, and nobody can tell. Never send it again without asking.
    MaybeSent,
    /// Something else, in words for Blank's own log and never for a person.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("the provider refused the sign-in"),
            Self::Unreachable => f.write_str("the provider could not be reached"),
            Self::PlaceTooOld => f.write_str("the place is too old"),
            Self::MaybeSent => f.write_str("the email may have been sent"),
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

    /// Gives the next batch of changes from `place`. With no place it starts with the newest
    /// emails, `NEWEST` of them, and the rest of their conversations.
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

/// Turns HTML into plain text: tags removed, entities decoded and white space tidied.
pub fn html_to_text(html: &str) -> String {
    mail_parser::html_to_text(html)
}

/// Reads the raw bytes of an email into the email type. The provider's ids and the place
/// to fetch each attachment from are left empty for the provider to fill in.
pub fn parse_raw(raw: &[u8], folder: Folder, read: bool) -> Result<Email, Error> {
    let message = MessageParser::new()
        .parse(raw)
        .ok_or_else(|| Error::Other("the raw email could not be parsed".to_string()))?;
    let from = message
        .from()
        .and_then(|list| list.first())
        .map(party_of)
        .unwrap_or_else(|| Party::new(None, ""));
    let message_id = message.message_id().map(|id| format!("<{id}>"));
    let in_reply_to = message.in_reply_to().and_then(|ids| join_ids(&ids));
    let references = message.references().and_then(|ids| join_ids(&ids));
    let text = message
        .text_bodies()
        .map(|body| normalize_text(&body))
        .collect::<Vec<_>>()
        .join("\n");
    let attachments = message
        .attachments()
        .map(|part| {
            let mime_type = part
                .content_type()
                .map(|kind| match kind.subtype() {
                    Some(subtype) => format!("{}/{}", kind.ctype(), subtype),
                    None => kind.ctype().to_string(),
                })
                .unwrap_or_else(|| "application/octet-stream".to_string());
            Attachment {
                name: part.attachment_name().unwrap_or("").to_string(),
                mime_type,
                size: part.decoded_len() as u64,
                fetch: Place::default(),
            }
        })
        .collect();
    Ok(Email {
        provider_id: String::new(),
        provider_thread_id: String::new(),
        message_id,
        in_reply_to,
        references,
        folder,
        from,
        to: parties(message.to()),
        cc: parties(message.cc()),
        bcc: parties(message.bcc()),
        subject: message.subject().unwrap_or("").to_string(),
        text,
        time: message.date().map(|date| date.to_timestamp()).unwrap_or(0),
        read,
        attachments,
    })
}

/// The bytes of one attachment of a raw email, counted as `parse_raw` lists them.
pub(crate) fn raw_attachment(raw: &[u8], index: usize) -> Option<Vec<u8>> {
    let message = MessageParser::new().parse(raw)?;
    message
        .attachments()
        .nth(index)
        .map(|part| part.decoded().into_owned())
}

fn party_of(mailbox: Mailbox<'_>) -> Party {
    Party::new(mailbox.name(), mailbox.address().unwrap_or(""))
}

fn parties(list: Option<AddressList<'_>>) -> Vec<Party> {
    list.map(|list| {
        list.mailboxes()
            .filter(|mailbox| mailbox.address().is_some())
            .map(party_of)
            .collect()
    })
    .unwrap_or_default()
}

fn join_ids(ids: &TextList<'_>) -> Option<String> {
    let all: Vec<String> = ids.iter().map(|id| format!("<{id}>")).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// A hash of what makes one email the same email for two people: its Message-ID, sender,
/// subject and time. It is 64 lower-case hex digits.
pub fn fingerprint(message_id: Option<&str>, from: &str, subject: &str, time: i64) -> String {
    let mut hasher = Sha256::new();
    hash_part(&mut hasher, message_id.unwrap_or("").as_bytes());
    hash_part(&mut hasher, from.to_lowercase().as_bytes());
    hash_part(&mut hasher, subject.as_bytes());
    hash_part(&mut hasher, time.to_string().as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn hash_part(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_be_bytes());
    hasher.update(bytes);
}

impl Email {
    /// The hash that is the same for two people who got the same email.
    pub fn fingerprint(&self) -> String {
        fingerprint(
            self.message_id.as_deref(),
            &self.from.address,
            &self.subject,
            self.time,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raw_email_is_read_as_one_email() {
        let raw = concat!(
            "From: Ann <Ann@Example.com>\r\n",
            "To: Bob <bob@example.com>, carol@example.com\r\n",
            "Subject: Report\r\n",
            "Date: Mon, 28 Dec 2026 09:30:00 +0100\r\n",
            "Message-ID: <one@example.com>\r\n",
            "In-Reply-To: <zero@example.com>\r\n",
            "References: <zero@example.com> <half@example.com>\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/mixed; boundary=\"b\"\r\n",
            "\r\n",
            "--b\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<p>Hello <b>world</b></p>\r\n",
            "--b\r\n",
            "Content-Type: application/pdf; name=report.pdf\r\n",
            "Content-Disposition: attachment; filename=report.pdf\r\n",
            "Content-Transfer-Encoding: base64\r\n",
            "\r\n",
            "JVBERi0xLjQK\r\n",
            "--b--\r\n",
        );
        let email = parse_raw(raw.as_bytes(), Folder::Inbox, false).unwrap();
        assert_eq!(email.from.name.as_deref(), Some("Ann"));
        assert_eq!(email.from.address, "ann@example.com");
        assert_eq!(email.to.len(), 2);
        assert_eq!(email.to[1].address, "carol@example.com");
        assert_eq!(email.message_id.as_deref(), Some("<one@example.com>"));
        assert_eq!(email.in_reply_to.as_deref(), Some("<zero@example.com>"));
        assert_eq!(
            email.references.as_deref(),
            Some("<zero@example.com> <half@example.com>")
        );
        assert_eq!(email.text.trim(), "Hello world");
        assert!(email.time > 0);
        assert_eq!(email.attachments.len(), 1);
        assert_eq!(email.attachments[0].name, "report.pdf");
        assert_eq!(email.attachments[0].mime_type, "application/pdf");
        assert_eq!(email.attachments[0].size, 9);
        assert_eq!(email.fingerprint().len(), 64);
    }

    #[test]
    fn the_fingerprint_is_the_same_for_the_same_email() {
        let first = fingerprint(Some("<one@example.com>"), "Ann@Example.com", "Report", 100);
        assert_eq!(
            first,
            fingerprint(Some("<one@example.com>"), "ann@example.com", "Report", 100)
        );
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_ne!(
            first,
            fingerprint(Some("<one@example.com>"), "ann@example.com", "Other", 100)
        );
        assert_eq!(
            html_to_text("<p>Hello <b>world</b> &amp; more</p>").trim(),
            "Hello world & more"
        );
    }
}
