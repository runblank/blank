//! The calls the app can make.

use blank_core::{BoardPage, CalendarPage, ListPage, SheetRef, TimelinePage};
use serde::{Serialize, de::DeserializeOwned};

mod whatsapp;

pub use whatsapp::*;

use crate::{
    Ask, Asked, BoardOf, CalendarOf, Decided, Decision, Halt, Nothing, RowsOf, SheetFound,
    SignInCode, SignInRedirect, SignInUrl, TimelineOf, TodayRows,
};

/// One call: its name on the wire, what it is asked with and what it answers.
pub trait Method {
    /// The call's name on the wire.
    const NAME: &'static str;
    /// What it is asked with.
    type Params: Serialize + DeserializeOwned + Send + 'static;
    /// What it answers.
    type Answer: Serialize + DeserializeOwned + Send + 'static;
}

/// Where the server stands. Answered whether the workspace is open or not.
pub struct Status;

impl Method for Status {
    const NAME: &'static str = "status";
    type Params = Nothing;
    type Answer = crate::Status;
}

/// Asks the server to look again at how the AI stands. Answered once a look is over.
pub struct Look;

impl Method for Look {
    const NAME: &'static str = "look";
    type Params = Nothing;
    type Answer = crate::Status;
}

/// How every offered AI stands and which one is chosen.
pub struct Ais;

impl Method for Ais {
    const NAME: &'static str = "ais";
    type Params = Nothing;
    type Answer = crate::Ais;
}

/// Picks the AI that what people ask for runs on, by the name of its adapter. Refused in
/// plain words when this server does not offer it.
pub struct PickAi;

impl Method for PickAi {
    const NAME: &'static str = "pick_ai";
    type Params = crate::AiPick;
    type Answer = crate::Status;
}

/// Hands the server the picture a window drew, or why it drew none.
pub struct Picture;

impl Method for Picture {
    const NAME: &'static str = "picture";
    type Params = crate::PictureAnswer;
    type Answer = Nothing;
}

/// Begins signing in: the server keeps the attempt's secrets and answers where the browser
/// should go. Answered whether the workspace is open or not.
pub struct SignInBegin;

impl Method for SignInBegin {
    const NAME: &'static str = "sign_in_begin";
    type Params = SignInRedirect;
    type Answer = SignInUrl;
}

/// Ends signing in with the code and state the browser came back with. Answered whether the
/// workspace is open or not.
pub struct SignInFinish;

impl Method for SignInFinish {
    const NAME: &'static str = "sign_in_finish";
    type Params = SignInCode;
    type Answer = crate::Status;
}

/// Signs out of Blank. Answered whether the workspace is open or not.
pub struct SignOut;

impl Method for SignOut {
    const NAME: &'static str = "sign_out";
    type Params = Nothing;
    type Answer = crate::Status;
}

/// What Today shows.
pub struct Today;

impl Method for Today {
    const NAME: &'static str = "today";
    type Params = Nothing;
    type Answer = TodayRows;
}

/// The workspace's lists.
pub struct Lists;

impl Method for Lists {
    const NAME: &'static str = "lists";
    type Params = Nothing;
    type Answer = crate::Lists;
}

/// Some rows of one list.
pub struct Rows;

impl Method for Rows {
    const NAME: &'static str = "rows";
    type Params = RowsOf;
    type Answer = ListPage;
}

/// Some rows of one list's board.
pub struct Board;

impl Method for Board {
    const NAME: &'static str = "board";
    type Params = BoardOf;
    type Answer = BoardPage;
}

/// The rows of one list's timeline.
pub struct Timeline;

impl Method for Timeline {
    const NAME: &'static str = "timeline";
    type Params = TimelineOf;
    type Answer = TimelinePage;
}

/// The rows of one list's calendar in a span of days.
pub struct Calendar;

impl Method for Calendar {
    const NAME: &'static str = "calendar";
    type Params = CalendarOf;
    type Answer = CalendarPage;
}

/// One thing's sheet.
pub struct Sheet;

impl Method for Sheet {
    const NAME: &'static str = "sheet";
    type Params = SheetRef;
    type Answer = SheetFound;
}

/// The workspace's pages.
pub struct Pages;

impl Method for Pages {
    const NAME: &'static str = "pages";
    type Params = Nothing;
    type Answer = crate::Pages;
}

/// One page of blocks.
pub struct Page;

impl Method for Page {
    const NAME: &'static str = "page";
    type Params = crate::PageRef;
    type Answer = crate::PageFound;
}

/// What the throwaway setup preview workspace is made from. Only the workspace's admin
/// may ask.
pub struct SetupPreview;

impl Method for SetupPreview {
    const NAME: &'static str = "workspace.setup_preview";
    type Params = Nothing;
    type Answer = crate::SetupPreview;
}

/// Approves a prepared row.
pub struct Approve;

impl Method for Approve {
    const NAME: &'static str = "approve";
    type Params = Decision;
    type Answer = Decided;
}

/// Takes an approval back.
pub struct Undo;

impl Method for Undo {
    const NAME: &'static str = "undo";
    type Params = Decision;
    type Answer = Decided;
}

/// Takes a row that waits, needs a look or failed off Today for good, and cancels one that
/// waits for its time.
pub struct Withdraw;

impl Method for Withdraw {
    const NAME: &'static str = "withdraw";
    type Params = Decision;
    type Answer = Decided;
}

/// Some of the person's actions with a time.
pub struct Scheduled;

impl Method for Scheduled {
    const NAME: &'static str = "scheduled";
    type Params = crate::ScheduledOf;
    type Answer = crate::ScheduledRows;
}

/// One action with a time, with everything the Scheduled page shows about it.
pub struct ScheduledAction;

impl Method for ScheduledAction {
    const NAME: &'static str = "scheduled_action";
    type Params = Decision;
    type Answer = crate::ScheduledFound;
}

/// Moves an action that waits for its time to another one.
pub struct Reschedule;

impl Method for Reschedule {
    const NAME: &'static str = "reschedule";
    type Params = crate::Reschedule;
    type Answer = Decided;
}

/// Runs an action at once that waits for its time, couldn't be done or was taken back. It is
/// answered when the action has started.
pub struct RunNow;

impl Method for RunNow {
    const NAME: &'static str = "run_now";
    type Params = Decision;
    type Answer = Decided;
}

/// Stops an action that runs.
pub struct StopAction;

impl Method for StopAction {
    const NAME: &'static str = "stop_action";
    type Params = Decision;
    type Answer = Decided;
}

/// Takes the canceling of an action back: it waits for its time again.
pub struct PutBack;

impl Method for PutBack {
    const NAME: &'static str = "put_back";
    type Params = Decision;
    type Answer = Decided;
}

/// Reads one row's stored values for the columns an origin declares.
pub struct Row;

impl Method for Row {
    const NAME: &'static str = "row";
    type Params = crate::RowOf;
    type Answer = crate::RowValues;
}

/// Offers the rows a link column can point at.
pub struct Options;

impl Method for Options {
    const NAME: &'static str = "options";
    type Params = crate::OptionsOf;
    type Answer = crate::Options;
}

/// Applies changes a person makes by hand.
pub struct Change;

impl Method for Change {
    const NAME: &'static str = "change";
    type Params = crate::HandChange;
    type Answer = crate::Changed;
}

/// Takes a hand change back.
pub struct UndoChange;

impl Method for UndoChange {
    const NAME: &'static str = "undo_change";
    type Params = crate::ChangeRef;
    type Answer = crate::Changed;
}

/// Runs an action a sheet or a page offers.
pub struct Act;

impl Method for Act {
    const NAME: &'static str = "act";
    type Params = crate::Act;
    type Answer = crate::Changed;
}

/// Asks for the different values of one shown column of a list, with their counts.
pub struct Values;

impl Method for Values {
    const NAME: &'static str = "values";
    type Params = crate::ValuesOf;
    type Answer = crate::Values;
}

/// Reads what has happened to one row of a sheet.
pub struct History;

impl Method for History {
    const NAME: &'static str = "history";
    type Params = crate::HistoryOf;
    type Answer = crate::History;
}

/// Asks the AI for something. The answer says which turn the request became.
pub struct Say;

impl Method for Say {
    const NAME: &'static str = "say";
    type Params = Ask;
    type Answer = Asked;
}

/// Stops a turn that waits or runs. Does nothing to one that is over.
pub struct Stop;

impl Method for Stop {
    const NAME: &'static str = "stop";
    type Params = Halt;
    type Answer = Nothing;
}

/// Asks the server to set the AI up: to install it when it is not installed, and to start
/// its sign-in when nobody is signed in. It is answered at once with where the server
/// stands, not when the set-up is over: a set-up can take minutes, and the app hears how
/// it goes through the status notices.
pub struct SetUp;

impl Method for SetUp {
    const NAME: &'static str = "set_up";
    type Params = Nothing;
    type Answer = crate::Status;
}

/// Stops a set-up that is under way. It is answered once that has stopped. With none under
/// way it changes nothing.
pub struct StopSetUp;

impl Method for StopSetUp {
    const NAME: &'static str = "stop_set_up";
    type Params = Nothing;
    type Answer = crate::Status;
}

/// The AI's model and effort, the choices its adapter offers, and the server's own version.
pub struct Settings;

impl Method for Settings {
    const NAME: &'static str = "settings";
    type Params = Nothing;
    type Answer = crate::Settings;
}

/// Keeps the AI's chosen model and effort. `None` for either lets the AI choose.
pub struct SetAi;

impl Method for SetAi {
    const NAME: &'static str = "set_ai";
    type Params = crate::AiChoice;
    type Answer = crate::Settings;
}

/// Keeps how a person arranged a list's columns for themselves.
pub struct Arrange;

impl Method for Arrange {
    const NAME: &'static str = "arrange";
    type Params = crate::Arrange;
    type Answer = crate::Arranged;
}

/// Puts a list or a page somewhere else in the sidebar, for everybody.
pub struct MoveInSidebar;

impl Method for MoveInSidebar {
    const NAME: &'static str = "move_in_sidebar";
    type Params = crate::MoveInSidebar;
    type Answer = crate::Arranged;
}

/// Asks this server for a fresh access token for the account it keeps.
pub struct AccountToken;

impl Method for AccountToken {
    const NAME: &'static str = "account_token";
    type Params = Nothing;
    type Answer = crate::AccountAccess;
}

/// Hands the account this server keeps to the app.
pub struct AccountHandOver;

impl Method for AccountHandOver {
    const NAME: &'static str = "account_hand_over";
    type Params = Nothing;
    type Answer = crate::HandedAccount;
}

/// Keeps a line open on a machine with a new pass for the same account. It is answered
/// with nothing when the pass is accepted.
pub struct Renew;

impl Method for Renew {
    const NAME: &'static str = "renew";
    type Params = crate::Renew;
    type Answer = crate::Nothing;
}

/// Hands the server what the AI's sign-in page sent the browser back to.
pub struct AiCameBack;

impl Method for AiCameBack {
    const NAME: &'static str = "ai_came_back";
    type Params = crate::AiBack;
    type Answer = Nothing;
}

/// Hands the server the code a person pasted from the AI's sign-in page.
pub struct AiCodeSubmit;

impl Method for AiCodeSubmit {
    const NAME: &'static str = "ai_code";
    type Params = crate::AiCode;
    type Answer = Nothing;
}

/// Says who works in the workspace besides the owner.
pub struct Team;

impl Method for Team {
    const NAME: &'static str = "team";
    type Params = crate::TeamAsk;
    type Answer = Nothing;
}

/// Reads the hour copies are made in the machine's time zone and when the newest copy in
/// the store was made. Only the owner may ask.
pub struct Backups;

impl Method for Backups {
    const NAME: &'static str = "backups";
    type Params = Nothing;
    type Answer = crate::BackupsState;
}

/// Keeps the hour copies are made in the machine's time zone. Only the owner may ask.
pub struct SetBackupHour;

impl Method for SetBackupHour {
    const NAME: &'static str = "set_backup_hour";
    type Params = crate::BackupHour;
    type Answer = crate::BackupsState;
}

/// Makes a fresh copy of the whole business on the machine. Only the owner may ask.
pub struct Export;

impl Method for Export {
    const NAME: &'static str = "export";
    type Params = Nothing;
    type Answer = crate::ExportReady;
}

/// Whether the workspace holds anything yet and which time zone this server works in. Only
/// the owner may ask.
pub struct Holds;

impl Method for Holds {
    const NAME: &'static str = "holds";
    type Params = Nothing;
    type Answer = crate::HoldsState;
}

/// Gets the whole business ready to be moved. Only on the app's own server, and only the
/// owner may ask.
pub struct PackUp;

impl Method for PackUp {
    const NAME: &'static str = "pack_up";
    type Params = Nothing;
    type Answer = crate::Packed;
}

/// Lets the business work again and removes the copy file a pack made. Only on the app's
/// own server, and only the owner may ask.
pub struct CarryOn;

impl Method for CarryOn {
    const NAME: &'static str = "carry_on";
    type Params = Nothing;
    type Answer = Nothing;
}

/// How the person's mailbox stands.
pub struct Mail;

impl Method for Mail {
    const NAME: &'static str = "mail";
    type Params = Nothing;
    type Answer = crate::mail::Mailbox;
}

/// Connects a Gmail mailbox with an app password.
pub struct MailConnectGmail;

impl Method for MailConnectGmail {
    const NAME: &'static str = "mail_connect_gmail";
    type Params = crate::mail::GmailConnect;
    type Answer = crate::mail::MailConnect;
}

/// Begins connecting an Outlook mailbox through Microsoft sign-in.
pub struct MailOutlookBegin;

impl Method for MailOutlookBegin {
    const NAME: &'static str = "mail_outlook_begin";
    type Params = crate::mail::OutlookBegin;
    type Answer = crate::mail::MailUrl;
}

/// Ends connecting an Outlook mailbox with what the browser came back with.
pub struct MailOutlookFinish;

impl Method for MailOutlookFinish {
    const NAME: &'static str = "mail_outlook_finish";
    type Params = crate::mail::OutlookFinish;
    type Answer = crate::mail::MailConnect;
}

/// Disconnects the person's mailbox and takes their mail out of Blank.
pub struct MailDisconnect;

impl Method for MailDisconnect {
    const NAME: &'static str = "mail_disconnect";
    type Params = Nothing;
    type Answer = Nothing;
}

/// One page of the person's threads.
pub struct MailThreads;

impl Method for MailThreads {
    const NAME: &'static str = "mail_threads";
    type Params = crate::mail::MailThreadsOf;
    type Answer = crate::mail::MailThreadPage;
}

/// One thread with all its emails.
pub struct MailThread;

impl Method for MailThread {
    const NAME: &'static str = "mail_thread";
    type Params = crate::mail::MailThreadOf;
    type Answer = crate::mail::MailThreadFound;
}

/// Marks threads read or unread.
pub struct MailMarkRead;

impl Method for MailMarkRead {
    const NAME: &'static str = "mail_mark_read";
    type Params = crate::mail::MailMarkReadOf;
    type Answer = Nothing;
}

/// Deletes threads, moving them to the provider's trash.
pub struct MailDelete;

impl Method for MailDelete {
    const NAME: &'static str = "mail_delete";
    type Params = crate::mail::MailDeleteOf;
    type Answer = Nothing;
}

/// Sends an email and answers the thread it is in.
pub struct MailSend;

impl Method for MailSend {
    const NAME: &'static str = "mail_send";
    type Params = crate::mail::MailSendOf;
    type Answer = crate::mail::MailSent;
}

/// Fetches one attachment's bytes.
pub struct MailAttachment;

impl Method for MailAttachment {
    const NAME: &'static str = "mail_attachment";
    type Params = crate::mail::MailAttachmentOf;
    type Answer = crate::mail::MailAttachmentFile;
}

/// What stands beside one thread for the AI.
pub struct MailBeside;

impl Method for MailBeside {
    const NAME: &'static str = "mail_beside";
    type Params = crate::mail::MailBesideOf;
    type Answer = crate::mail::MailBeside;
}

/// Asks the AI to read the newest email of these threads.
pub struct MailReadByAi;

impl Method for MailReadByAi {
    const NAME: &'static str = "mail_read_by_ai";
    type Params = crate::mail::MailReadByAiOf;
    type Answer = crate::Nothing;
}

/// Reads the threads with any of these addresses on an email.
pub struct MailOfAddresses;

impl Method for MailOfAddresses {
    const NAME: &'static str = "mail_of_addresses";
    type Params = crate::mail::MailOfAddressesOf;
    type Answer = crate::mail::MailOfAddresses;
}

/// Turns an address on or off for the person's own mailbox.
pub struct MailAiAddress;

impl Method for MailAiAddress {
    const NAME: &'static str = "mail_ai_address";
    type Params = crate::mail::MailAiAddressOf;
    type Answer = crate::Nothing;
}
