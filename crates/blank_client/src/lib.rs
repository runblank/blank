//! The app's side of the Blank protocol: a connection to a Blank server, and a server of
//! the app's own on this computer.

mod connection;
mod line;
mod local;
mod sign_in;

pub use blank_protocol::SignInService;
pub use connection::{Connection, Notices};
pub use line::{Line, PassAnswer, Passes, Place, Reason, Update, Updates, Waits};
pub use local::{Ended, LocalServer, Restarts, Setup};
pub use sign_in::{Callback, Catcher, GiveUp, blank_sign_in, open_in_browser};
pub use sign_in::{CameBack, PageCatcher};

pub mod cloud;
pub mod web;

pub use blank_account::{
    AccessError, Account, AddedPerson, Billing, Broken, CallError, Checkout, Cloud, CloudError,
    CopyFile, KEPT_FILE, KeptAccount, Me, Pass, People, Person, PersonState, Plan, Prices, Role,
    Service, Tokens, Workspace, WorkspaceState,
};
pub use cloud::{CloudPasses, block_on, wait_for_browser};
