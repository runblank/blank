//! A line to a Blank machine: opens over TLS, shows a pass, renews it and comes back.

use std::{future::Future, pin::Pin};

use blank_protocol::{Method, Nothing};
use serde_json::Value;

/// One place to open a line to, with the pass it shows. It has no `Debug`, so that the
/// pass is never printed by accident.
#[derive(Clone)]
pub struct Place {
    /// The machine's address: `https://<host>`, or `http://127.0.0.1:<port>` for a stand-in.
    pub address: String,
    /// The host's cookie for that address, when it has one.
    pub cookie: Option<String>,
    /// The pass the machine checks.
    pub pass: String,
    /// When the pass ends, in seconds since 1970.
    pub ends: u64,
}

/// Why a line ends and does not come back by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The person must sign in again.
    SignInAgain,
    /// There is no workspace for this account.
    NoWorkspace,
    /// The subscription is over.
    Closed,
    /// The machine does not let this account in.
    NotLetIn,
    /// The machine speaks another version of the protocol.
    OtherVersion,
}

/// What asking for the next place and pass answers.
pub enum PassAnswer {
    /// A place to open a line to, with its pass.
    Place(Place),
    /// The service cannot be reached now.
    Unreachable,
    /// The machine is still starting; ask again after that many seconds.
    Starting { seconds: u64 },
    /// Waiting does not heal this reason.
    Stop(Reason),
}

/// Something a line can ask, any number of times, for the next place and pass.
pub trait Passes: Send + 'static {
    /// Asks for the next place and pass.
    fn next(&mut self) -> Pin<Box<dyn Future<Output = PassAnswer> + Send + '_>>;
}

impl<T: Passes + ?Sized> Passes for Box<T> {
    fn next(&mut self) -> Pin<Box<dyn Future<Output = PassAnswer> + Send + '_>> {
        (**self).next()
    }
}

/// The call that renews the pass an open line shows. It is declared here until the
/// protocol crate names it.
pub struct Renew;

impl Method for Renew {
    const NAME: &'static str = "renew";
    type Params = Value;
    type Answer = Nothing;
}
