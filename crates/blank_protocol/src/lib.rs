//! The Blank protocol: what the app and the Blank server say to each other.
//!
//! One WebSocket connection carries JSON-RPC 2.0 messages, one in each text frame. The app
//! asks and the server answers, and the server sends a notice when something changed.
//! Every call is a type in [`call`]: its name on the wire, what it is asked with and what
//! it answers.

pub mod call;
mod find;
mod frame;
mod hand;
pub mod mail;
mod start;

mod pages;

mod looks;
mod picture;

mod scheduled;

mod types;

pub mod whatsapp;

pub use call::Method;
pub use find::{
    Act, BoardColumnMore, BoardColumnShowing, BoardOf, CalendarDayMore, CalendarDayShowing,
    CalendarOf, TimelineOf, Values, ValuesOf,
};
pub use frame::{Failure, Frame, Message, code};
pub use hand::{ChangeRef, Changed, Choice, HandChange, Options, OptionsOf, RowOf, RowValues};
pub use looks::{Arrange, Arranged, MoveInSidebar};
pub use picture::{
    LookAt, LookContent, LookSize, LookView, LookWorkspace, PictureAnswer, PictureAsked,
};
pub use start::{Boot, Ready, SERVER_FLAG, SignInService};

pub use pages::{PageFound, PageRef, Pages};

pub use scheduled::{
    AskedWords, Progress, Reschedule, ScheduledAction, ScheduledFound, ScheduledOf, ScheduledPart,
    ScheduledPlace, ScheduledRow, ScheduledRows, ScheduledState,
};

pub use types::{
    AccountStanding, AiChoice, AiPick, AiSettings, Ais, Ask, Asked, Cell, ContextItem, Decided,
    Decision, Halt, History, HistoryOf, Lists, Named, Nothing, Notice, PreviewChange, RowsOf,
    Settings, SetupPreview, SheetFound, SignInCode, SignInFailure, SignInRedirect, SignInUrl,
    Status, TeamAsk, TodayRows, WorkspacePhase,
};
pub use types::{AiBack, AiCode};

/// The version of the protocol this crate speaks. The app names it when it connects, and a
/// server that speaks another one turns the app away.
pub const PROTOCOL_VERSION: u32 = 1;

/// The path of the WebSocket endpoint.
pub const WS_PATH: &str = "/ws";

/// The path and query the app connects to: the endpoint, and the version the app speaks.
pub fn ws_path_and_query() -> String {
    format!("{WS_PATH}?protocol={PROTOCOL_VERSION}")
}

pub use types::{AccountAccess, HandedAccount, Renew};
pub use types::{BackupHour, BackupsState, ExportReady};

pub use types::{HoldsState, Packed};

pub use mail::{
    GmailConnect, MOST_ATTACHMENT_BYTES, MailAddressPermission, MailAiAddressOf, MailAttachment,
    MailAttachmentFile, MailAttachmentOf, MailBeside, MailBesideOf, MailConnect,
    MailConnectFailure, MailDeleteOf, MailFolder, MailKind, MailMarkReadOf, MailMessage,
    MailOfAddresses, MailOfAddressesOf, MailOutAttachment, MailParty, MailReadByAiOf, MailSendOf,
    MailSent, MailStanding, MailThreadFound, MailThreadLine, MailThreadOf, MailThreadPage,
    MailThreadsOf, MailUrl, Mailbox, OutlookBegin, OutlookFinish,
};
