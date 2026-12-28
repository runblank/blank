//! What the app and the server say to each other about mail.

use serde::{Deserialize, Serialize};

/// The most bytes all attachments of one email may take together.
pub const MOST_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;

/// Which kind of mailbox a person connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailKind {
    Gmail,
    Outlook,
}

/// Which folder an email is kept in. Drafts, spam and trash are not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailFolder {
    Inbox,
    Sent,
    Archive,
}

/// How keeping a mailbox up to date stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MailStanding {
    /// A fetch is under way: `fetched` emails so far, of `total` when known.
    Fetching {
        fetched: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
    },
    /// The mailbox is up to date.
    Connected,
    /// The provider cannot be reached. Blank tries again by itself.
    Offline,
    /// The password or sign-in no longer works. The person must connect again.
    Refused,
}

/// How the mailbox stands: none, or whose it is and how keeping it up to date stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Mailbox {
    /// This person has no mailbox.
    None,
    /// This person's mailbox.
    Connected {
        kind: MailKind,
        address: String,
        /// How many threads in the mailbox have anything unread.
        unread: u64,
        standing: MailStanding,
    },
}

/// Why connecting a mailbox did not work. These are kinds, not words for the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailConnectFailure {
    WrongPassword,
    NotReached,
    Refused,
    Other,
}

/// The answer to connecting a mailbox: how it stands, or why it did not connect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum MailConnect {
    /// It connected; the mailbox stands as this.
    Connected { mailbox: Mailbox },
    /// It did not connect, for this kind of reason.
    Failed { why: MailConnectFailure },
}

/// Asks to connect a Gmail mailbox with an app password. It has no `Debug`, so that the
/// password is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GmailConnect {
    pub address: String,
    /// The app password for the mailbox.
    pub password: String,
}

/// Asks to begin connecting an Outlook mailbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlookBegin {
    /// The app's own loopback address the browser comes back to.
    pub redirect: String,
}

/// Where the browser should go to sign in to Outlook. It has no `Debug`, so that the
/// sign-in state in the address is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailUrl {
    pub url: String,
}

/// The state and code the browser came back with. It has no `Debug`, so that they are
/// never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlookFinish {
    pub state: String,
    pub code: String,
}

/// One person on an email: their name, when known, and address.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailParty {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub address: String,
}

/// One thread as a list shows it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailThreadLine {
    pub id: i64,
    /// The people on the thread.
    pub people: Vec<MailParty>,
    pub subject: String,
    /// The first words of the newest email.
    pub preview: String,
    /// The time of the newest email, in seconds since 1970 (UTC).
    pub time: i64,
    /// Whether anything in the thread is unread.
    pub unread: bool,
    /// How many emails the thread holds.
    pub count: u32,
    /// Whether anything in the thread has an attachment.
    pub attachments: bool,
}

/// One page of threads and how many threads there are in all.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailThreadPage {
    pub threads: Vec<MailThreadLine>,
    pub total: u64,
}

/// Asks for one page of threads. With words, the search looks through all folders.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailThreadsOf {
    /// The folder whose threads are listed when there are no search words.
    pub folder: MailFolder,
    /// Words a person typed, matched in addresses, names, subject and text. May be empty.
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub offset: u32,
    pub limit: u32,
}

/// Asks for one thread and all its emails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailThreadOf {
    pub thread: i64,
}

/// One attachment as a message lists it: what it is called, its type and how many bytes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAttachment {
    pub id: i64,
    pub name: String,
    pub mime_type: String,
    pub size: u64,
}

/// One email in a thread.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMessage {
    pub id: i64,
    pub folder: MailFolder,
    pub from: MailParty,
    #[serde(default)]
    pub to: Vec<MailParty>,
    #[serde(default)]
    pub cc: Vec<MailParty>,
    #[serde(default)]
    pub bcc: Vec<MailParty>,
    pub subject: String,
    pub text: String,
    /// In seconds since 1970 (UTC).
    pub time: i64,
    pub read: bool,
    #[serde(default)]
    pub attachments: Vec<MailAttachment>,
}

/// One thread with all its emails, oldest first.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailThreadFound {
    pub id: i64,
    pub subject: String,
    pub people: Vec<MailParty>,
    pub messages: Vec<MailMessage>,
}

/// Asks to mark threads read or unread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailMarkReadOf {
    pub threads: Vec<i64>,
    pub read: bool,
}

/// Asks to delete threads, moving them to the provider's trash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailDeleteOf {
    pub threads: Vec<i64>,
}

/// One attachment to send: its name and its bytes, base64 encoded.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailOutAttachment {
    pub name: String,
    /// The bytes, base64 encoded.
    pub bytes: String,
}

/// Asks to send an email. All its attachments together may take at most
/// [`MOST_ATTACHMENT_BYTES`] bytes. It has no `Debug`, so that its words and addresses
/// are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailSendOf {
    pub to: Vec<MailParty>,
    #[serde(default)]
    pub cc: Vec<MailParty>,
    #[serde(default)]
    pub bcc: Vec<MailParty>,
    #[serde(default)]
    pub subject: String,
    pub text: String,
    #[serde(default)]
    pub attachments: Vec<MailOutAttachment>,
    /// The email in Blank this replies to. At most one of `reply_to` and `forward`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<i64>,
    /// The email in Blank this forwards. At most one of `reply_to` and `forward`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward: Option<i64>,
}

/// The thread an email was sent in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailSent {
    pub thread: i64,
}

/// Asks for one attachment's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAttachmentOf {
    pub attachment: i64,
}

/// One attachment's name, type and bytes. It has no `Debug`, so that the bytes are never
/// printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAttachmentFile {
    pub name: String,
    pub mime_type: String,
    /// The bytes, base64 encoded.
    pub bytes: String,
}

/// Asks what stands beside one thread for the AI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailBesideOf {
    pub thread: i64,
}

/// What stands beside one thread for the AI. It has no `Debug`, so that no address or
/// email words are printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailBeside {
    /// A reading of this thread is waiting or under way.
    pub reading: bool,
    /// The newest email of the thread was read.
    pub read: bool,
    /// The other side of the thread, when it is not a teammate and is on no record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stranger: Option<MailParty>,
    /// The row this thread has on Today, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<blank_core::TodayItem>,
}

/// Asks the AI to read the newest email of these threads straight away. It has no `Debug`,
/// so that the address to add is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailReadByAiOf {
    pub threads: Vec<i64>,
    /// An address to add to a record, when one was named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub add: Option<String>,
}

/// Asks for the threads of one record that hold one of its addresses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailOfRecordOf {
    /// The list the record belongs to.
    pub list: String,
    /// The record's key object.
    pub key: serde_json::Value,
    #[serde(default)]
    pub offset: u32,
    pub limit: u32,
}

/// One address of a record and whether the AI may read its mail by itself.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAddressPermission {
    pub address: String,
    #[serde(alias = "allowed", alias = "read")]
    pub may_read: bool,
}

/// One page of a person's threads with an address on a record, and each address with
/// whether the AI may read it. It has no `Debug`, so that no address is printed by
/// accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailOfRecord {
    pub threads: Vec<MailThreadLine>,
    pub total: u64,
    #[serde(default)]
    pub addresses: Vec<MailAddressPermission>,
}

/// Turns one address on or off for the person's own mailbox. It has no `Debug`, so that
/// the address is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAiAddressOf {
    pub address: String,
    #[serde(alias = "allowed", alias = "read")]
    pub may_read: bool,
}
