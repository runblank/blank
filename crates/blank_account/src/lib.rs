//! Blank's account with the sign-in service: its client, the kept account and the
//! Cloud service's own client.

mod cloud;
mod kept;
mod service;

pub use kept::KEPT_FILE;

pub use cloud::{
    AddedPerson, Billing, CLOUD_ADDRESS, CallError, Checkout, Cloud, CloudError, CopyFile, Me,
    Pass, People, Person, PersonState, Plan, Prices, Role, Workspace, WorkspaceState,
};
pub use kept::{AccessError, KeptAccount};
pub use service::allowed;
pub use service::{Account, Broken, Renewal, Service, Started, Tokens};
