//! How the app starts a server of its own on this computer.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::SetupPreview;

/// The argument that makes a Blank program run as the server.
pub const SERVER_FLAG: &str = "--server";

/// The sign-in service a server asks people to sign in with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInService {
    /// The issuer address of the service.
    pub issuer: String,
    /// The client id of Blank's app with the service.
    pub client: String,
}

/// What the app writes to the server's standard input when it starts it: one line of JSON.
/// It has no `Debug`, so that the secret is never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boot {
    /// What the app must show to be let in.
    pub secret: String,
    /// The workspace's folder. `None` is the normal one.
    #[serde(default)]
    pub state_dir: Option<PathBuf>,
    /// Where the database's programs are kept. `None` is the normal place.
    #[serde(default)]
    pub install_dir: Option<PathBuf>,
    /// The AI that what people ask for runs on, by the name of its adapter. `None` is the
    /// normal one. When given, it is the only one offered.
    #[serde(default)]
    pub agent: Option<String>,
    /// The AIs a person can choose from, by the names of their adapters, in the order
    /// offered. `None` is the normal ones. A single AI in `agent` is the only one offered
    /// instead.
    #[serde(default)]
    pub offered: Option<Vec<String>>,
    /// The sign-in service the server asks people to sign in with. `None` asks for no
    /// sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignInService>,
    /// A copy file to open in the place of what is here before the server opens anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_copy: Option<PathBuf>,
    /// The id of the person's wish to open that copy, new for each try.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_copy_id: Option<String>,
    /// What the throwaway setup preview workspace is made from, when this server opens one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<SetupPreview>,
}

/// What the server writes to its standard output once it listens: one line of JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ready {
    /// The version of the protocol it speaks.
    pub protocol: u32,
    /// The port it listens on, on this computer only.
    pub port: u16,
}
