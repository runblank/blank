//! What calls are asked with, what they answer, and what the server says unasked.

use blank_core::{AiSetup, AiStanding, ListSummary, Sheet, SheetRef, TodayItem, Turn};
use blank_core::{Filter, SortBy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub use blank_core::History;
pub use blank_core::{AiChoice, AiSettings, Named, Settings};

/// Which AI is chosen and how every offered AI stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ais {
    /// How each offered AI stands, in the order offered.
    pub ais: Vec<AiStanding>,
    /// The adapter's name of the chosen AI.
    pub chosen: String,
    /// Whether a person picked the chosen AI yet. False while it is only the default.
    #[serde(default, skip_serializing_if = "is_false")]
    pub picked: bool,
}

/// Whether a flag is false, so it is left off the wire while it is.
fn is_false(value: &bool) -> bool {
    !*value
}

/// Picks the AI that what people ask for runs on, by the name of its adapter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiPick {
    /// The adapter's name, such as `codex`.
    pub adapter: String,
}

/// Asked with nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nothing {}

/// Where the server stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub workspace: WorkspacePhase,
    /// The work asked of the AI: what is not over yet and the last of what is, oldest
    /// first.
    #[serde(default)]
    pub turns: Vec<Turn>,
    /// How the AI stands. `None` until Blank's first look is over: it is still looking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<AiStanding>,
    /// How every offered AI stands, in the order offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ais: Vec<AiStanding>,
    /// The adapter's name of the chosen AI. `None` when a status does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<String>,
    /// Whether a person picked the chosen AI yet. False while it is only the default.
    #[serde(default, skip_serializing_if = "is_false")]
    pub picked: bool,
    /// How setting the AI up stands.
    #[serde(default)]
    pub setup: AiSetup,
    /// Whether the person using Blank may ask the AI. True while the workspace is not
    /// open, so the first run and a workspace that failed to open look as they always have.
    #[serde(default = "ai_allowed_by_default")]
    pub ai_allowed: bool,
    /// Whether the person using Blank is the workspace's admin. True while the workspace is
    /// not open, so the first run and a workspace that failed to open look as they always have.
    #[serde(default = "admin_by_default")]
    pub admin: bool,
    /// How signing in to Blank stands. Missing reads as not asked.
    #[serde(default)]
    pub account: Box<AccountStanding>,
    /// Why opening a copy in place of the workspace did not work, when it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_problem: Option<String>,
}

/// Whether a person may ask the AI when a status does not say: true, as it always was.
fn ai_allowed_by_default() -> bool {
    true
}

/// Whether the person using Blank is the workspace's admin when a status does not say: true,
/// as it always was.
fn admin_by_default() -> bool {
    true
}

/// How signing in to Blank stands. It has no `Debug`, so that an account's email and name
/// are never printed by accident.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AccountStanding {
    /// This server asks for no sign-in.
    #[default]
    NotAsked,
    /// Sign-in is asked for and nobody is signed in.
    SignedOut {
        /// Why the last attempt failed, when one did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        failed: Option<SignInFailure>,
    },
    /// Someone is signed in.
    SignedIn {
        /// The account's email, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<String>,
        /// The account's name, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

impl fmt::Debug for AccountStanding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountStanding::NotAsked => f.write_str("AccountStanding::NotAsked"),
            AccountStanding::SignedOut { .. } => f.write_str("AccountStanding::SignedOut"),
            AccountStanding::SignedIn { .. } => f.write_str("AccountStanding::SignedIn"),
        }
    }
}

/// Why a sign-in attempt did not get through. It has no `Debug`, so that another account's
/// email is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignInFailure {
    /// The sign-in service could not be reached.
    Unreachable,
    /// The service refused the code, or the state did not match.
    Refused,
    /// The workspace belongs to another account.
    OtherOwner {
        /// That account's email, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<String>,
    },
}

impl fmt::Debug for SignInFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignInFailure::Unreachable => f.write_str("SignInFailure::Unreachable"),
            SignInFailure::Refused => f.write_str("SignInFailure::Refused"),
            SignInFailure::OtherOwner { .. } => f.write_str("SignInFailure::OtherOwner"),
        }
    }
}

/// Where opening the workspace stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum WorkspacePhase {
    Opening,
    Open,
    /// It could not be opened. `reason` says why.
    Failed {
        reason: String,
    },
}

/// What Today shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayRows {
    /// The day as Today's title says it: `Friday, December 18`. `None` when it could not
    /// be read.
    pub day: Option<String>,
    /// The day as `YYYY-MM-DD`, the database's own day. `None` when it could not be read.
    #[serde(default)]
    pub date: Option<String>,
    /// The name of the workspace's time zone, in which its times are told.
    #[serde(default)]
    pub time_zone: Option<String>,
    pub items: Vec<TodayItem>,
    /// How many of the person's actions wait for their time.
    #[serde(default)]
    pub scheduled: u64,
}

/// The workspace's lists, lowest `order` first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lists {
    pub lists: Vec<ListSummary>,
    /// Whether this person may move lists and pages in the sidebar.
    #[serde(default)]
    pub may_arrange: bool,
}

/// Which rows of a list to read. It has no `Debug`, so that a search text is never
/// printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowsOf {
    /// The list's id.
    pub list: String,
    /// The process whose rows to read. `None` reads the whole list.
    #[serde(default)]
    pub scope: Option<String>,
    /// How many rows to read at most.
    pub limit: u32,
    /// How many rows to skip first.
    #[serde(default)]
    pub offset: u32,
    /// How to order the rows. `None` keeps the view's own order.
    #[serde(default)]
    pub sort: Option<SortBy>,
    /// Words a person typed. Only the first 200 characters count.
    #[serde(default)]
    pub search: Option<String>,
    /// The conditions every matching row must hold.
    #[serde(default)]
    pub filters: Vec<Filter>,
}

/// One thing's sheet. `None` when there is no such thing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetFound {
    pub sheet: Option<Sheet>,
}

/// Asks for the history of one row, as a sheet declares it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryOf {
    pub row: blank_core::RowRef,
    pub from: blank_core::Origin,
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

/// What the throwaway preview workspace is made from: the waiting rows that stand for a
/// structure change, their changes in the order they are approved, and the example rows.
/// It has no `Debug`, so that the rows it holds are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupPreview {
    /// The Today rows it was made from, in id order.
    pub rows: Vec<i64>,
    /// The changes of those rows, in the order they are approved.
    pub changes: Vec<PreviewChange>,
    /// The example rows as JSON text in the shape `propose_rows` takes, when a row has
    /// any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub examples: Option<String>,
}

/// One waiting change of the setup preview: its words and the rows it carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewChange {
    /// The change's title.
    pub title: String,
    /// What the change does, in words.
    pub up: String,
    /// What taking the change back does, in words.
    pub down: String,
    /// The rows the change carries, as JSON text, when it carries any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<String>,
}

/// A decision about a prepared row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    /// The row's id.
    pub proposal: i64,
}

/// How a decision went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decided {
    /// False when the workspace refused it.
    pub done: bool,
    /// Why the workspace refused it, in one plain sentence for the person.
    #[serde(default)]
    pub refusal: Option<String>,
    /// When it will happen, in seconds since 1970, for a row that waits for its time now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// One cell of a row, as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    /// The column's name.
    pub column: String,
    /// What the cell says.
    pub text: String,
}

/// Something the person was looking at when they asked. The app names it, and the server
/// reads what it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContextItem {
    /// The person was on Today.
    Today,
    /// The person was in a list, or in one of its processes.
    List {
        /// The list's id.
        list: String,
        /// The process, when the list showed only one.
        #[serde(default)]
        scope: Option<String>,
    },
    /// The person was on a page.
    Page {
        /// The page's id: the part after `page_` in its function's name.
        page: String,
    },
    /// The person had a sheet open.
    Sheet { at: SheetRef },
    /// The row of Today the person was on.
    TodayRow { proposal: i64 },
    /// The person had a file open in Blank.
    File {
        /// The file's full path.
        path: String,
    },
    /// The row of a list the person was on, as the list showed it.
    ListRow {
        /// The list's id.
        list: String,
        cells: Vec<Cell>,
        /// The sheet the row opens, if it opens one.
        #[serde(default)]
        opens: Option<SheetRef>,
    },
    /// The person had a file open that belongs to a row.
    RowFile {
        /// The sheet whose row shows the file.
        at: SheetRef,
        /// The stored value of the row's file field.
        value: String,
    },
    /// The person was on the Scheduled page.
    Scheduled {
        /// The action that was open on it.
        #[serde(default)]
        proposal: Option<i64>,
    },
}

/// Asks the server to begin signing in. It has no `Debug`, so that the address is not
/// printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInRedirect {
    /// The address the browser comes back to, on this computer only.
    pub redirect: String,
}

/// Where the browser should go to sign in. It has no `Debug`, so that the attempt's secrets
/// are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInUrl {
    /// The sign-in page's address.
    pub url: String,
}

/// The code and state the browser came back with. It has no `Debug`, so that they are never
/// printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInCode {
    /// The code the sign-in service gave the browser.
    pub code: String,
    /// The state that matches this attempt.
    pub state: String,
}

/// The people who work in the workspace besides the owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamAsk {
    /// Their email addresses. The owner's own address is passed over.
    pub emails: Vec<String>,
}

/// A request to the AI. It has no `Debug`, so that what a person typed is never printed by
/// accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// An id the app makes for this request: 8 to 64 letters, digits, `-` or `_`. Asking
    /// again with the same id gives the same turn back, so nothing runs twice.
    pub request: String,
    /// The person's own words.
    pub text: String,
    /// What the person was looking at.
    #[serde(default)]
    pub context: Vec<ContextItem>,
    /// The thread to go on in. `None` starts a new one.
    #[serde(default)]
    pub thread: Option<i64>,
    /// Whether the person spoke the words rather than typed them. Missing reads as no.
    #[serde(default, skip_serializing_if = "is_false")]
    pub spoken: bool,
}

/// The turn a request became. It is stored and waits; how it goes is told in `status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub turn: i64,
    pub thread: i64,
}

/// Which turn to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Halt {
    pub turn: i64,
}

/// Something the server says without being asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// What the workspace holds may have changed: read again what is shown.
    Changed,
    /// The server's own state changed. This is the new one.
    Status(Box<Status>),
    /// The server asks a window to draw a picture of a screen.
    Picture(Box<crate::PictureAsked>),
    /// Something in this person's mailbox changed: how the mailbox stands now.
    Mail(Box<crate::Mailbox>),
    /// Something in WhatsApp changed: read again the parts it names.
    WhatsApp(crate::whatsapp::WhatsAppNews),
    /// An action with a time started, moved on, ended or was moved: read Today and the open
    /// Scheduled page again.
    Scheduled,
}

impl Notice {
    /// The notice's name on the wire.
    pub fn name(&self) -> &'static str {
        match self {
            Notice::Changed => "changed",
            Notice::Status(_) => "status",
            Notice::Picture(_) => "picture",
            Notice::Mail(_) => "mail",
            Notice::WhatsApp(_) => "whatsapp",
            Notice::Scheduled => "scheduled",
        }
    }

    /// What the notice carries, when it carries anything.
    pub(crate) fn params(&self) -> Option<Value> {
        match self {
            Notice::Changed | Notice::Scheduled => None,
            Notice::Status(status) => serde_json::to_value(status).ok(),
            Notice::Picture(asked) => serde_json::to_value(asked).ok(),
            Notice::Mail(mailbox) => serde_json::to_value(mailbox).ok(),
            Notice::WhatsApp(news) => serde_json::to_value(news).ok(),
        }
    }

    /// Reads a notice. `None` for one this version does not know.
    pub fn read(name: &str, params: Value) -> Option<Notice> {
        match name {
            "changed" => Some(Notice::Changed),
            "scheduled" => Some(Notice::Scheduled),
            "status" => serde_json::from_value(params)
                .ok()
                .map(|status| Notice::Status(Box::new(status))),
            "picture" => serde_json::from_value(params)
                .ok()
                .map(|asked| Notice::Picture(Box::new(asked))),
            "mail" => serde_json::from_value(params)
                .ok()
                .map(|mailbox| Notice::Mail(Box::new(mailbox))),
            "whatsapp" => serde_json::from_value(params).ok().map(Notice::WhatsApp),
            _ => None,
        }
    }
}

/// A new pass for a line that is open on a machine. It has no `Debug`, so that the pass is
/// never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renew {
    /// The new pass.
    pub pass: String,
}

/// The path and query the AI's sign-in page sent the browser back to. It has no `Debug`,
/// so that the code and state it carries are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiBack {
    /// The path and query the browser came back with.
    pub target: String,
}

/// The code a person pasted from the AI's sign-in page. It has no `Debug`, so that it is
/// never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiCode {
    /// The code the page showed.
    pub code: String,
}

/// A fresh access token for the account the server keeps. It has no `Debug`, so that the
/// token is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountAccess {
    /// The access token.
    pub access: String,
}

/// The account the server keeps, handed to the app. It has no `Debug`, so that its refresh
/// token, email and name are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedAccount {
    /// The token that keeps the person signed in.
    pub refresh: String,
    /// The account's id as the sign-in service gives it.
    pub id: String,
    /// The account's email address, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The account's name, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The hour copies are made in the machine's time zone, or `None` for automatic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupHour {
    pub hour: Option<u8>,
}

/// When the next copy is planned and when the newest one was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupsState {
    pub hour: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

/// A fresh copy of the whole business, ready to download. It has no `Debug`, so that the
/// export's id is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportReady {
    pub export: String,
    pub bytes: u64,
    pub made_at: String,
}

#[cfg(test)]
mod tests {
    use blank_core::{AiSetup, FailedSetup, SetupFailure, SetupStep};
    use serde_json::json;

    use super::*;

    #[test]
    fn a_today_without_date_reads_as_none() {
        let today: TodayRows = serde_json::from_value(json!({
            "day": "Friday, December 18",
            "items": [],
        }))
        .unwrap();
        assert_eq!(today.date, None);
    }

    #[test]
    fn a_status_without_account_reads_as_not_asked() {
        let status: Status = serde_json::from_value(json!({
            "workspace": {"phase": "open"},
            "turns": [],
        }))
        .unwrap();
        assert_eq!(*status.account, AccountStanding::NotAsked);
    }

    #[test]
    fn a_status_without_setup_reads_as_the_default() {
        let status: Status = serde_json::from_value(json!({
            "workspace": {"phase": "open"},
            "turns": [],
        }))
        .unwrap();
        assert_eq!(status.setup, AiSetup::default());

        let setup = AiSetup {
            can_install: true,
            can_sign_in: true,
            step: Some(SetupStep::SigningIn),
            failed: Some(FailedSetup {
                step: SetupStep::Installing,
                why: SetupFailure::TookTooLong,
            }),
            page: None,
        };
        let written = serde_json::to_value(&setup).unwrap();
        assert_eq!(
            written,
            json!({
                "can_install": true,
                "can_sign_in": true,
                "step": "signing_in",
                "failed": {"step": "installing", "why": "took_too_long"},
            })
        );
        assert_eq!(serde_json::from_value::<AiSetup>(written).unwrap(), setup);
    }
}

/// Whether the workspace holds anything yet, and the time zone this server works in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldsState {
    /// Whether there is anything here yet: an approved change, a table of the business or
    /// a file.
    pub holds: bool,
    /// The time zone this server works in, as the tz database names it.
    pub time_zone: String,
}

/// The copy file a pack made of the whole business.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Packed {
    /// Where the copy file is kept.
    pub path: String,
    /// How many bytes the copy file is.
    pub bytes: u64,
    /// The SHA-256 of the copy file, in lower-case hex.
    pub sha256: String,
    /// How many files the copy holds.
    pub files: u64,
    /// How many bytes of the copy file come before the first file it holds.
    pub files_from: u64,
}
