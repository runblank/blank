//! Blank's account with the sign-in service: its client, the kept account and the
//! Cloud service's own client.

mod kept;
mod service;

pub use kept::{AccessError, KeptAccount};
pub use service::{Account, Broken, Renewal, Service, Started, Tokens};
