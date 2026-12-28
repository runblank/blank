//! How an AI stands on this computer: whether its program is installed and somebody is
//! signed in.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How an AI stands on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiState {
    /// It is installed and somebody is signed in.
    Ready,
    /// It is installed and nobody is signed in.
    NotSignedIn,
    /// Its program was not found on this computer.
    NotInstalled,
    /// It could not be found out.
    Unknown,
}

impl AiState {
    /// The state as a fixed word, for logs and the wire.
    pub fn code(self) -> &'static str {
        match self {
            AiState::Ready => "ready",
            AiState::NotSignedIn => "not_signed_in",
            AiState::NotInstalled => "not_installed",
            AiState::Unknown => "unknown",
        }
    }
}

/// How an AI stands on this computer, as its adapter tells it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiStanding {
    /// The name of the adapter that runs it, such as `claude`.
    pub adapter: String,
    /// The AI's name as a person knows it, such as `Claude Code`.
    pub name: String,
    /// How it stands.
    pub state: AiState,
    /// Its program's version, when it is installed and says one.
    #[serde(default)]
    pub version: Option<String>,
    /// The line a person types in a terminal to sign in, when the adapter names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<String>,
    /// The address of the web page that tells how to install it, when the adapter names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_page: Option<String>,
}

/// The part of setting an AI up that is under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupStep {
    /// Blank is installing the AI's program.
    Installing,
    /// The AI's own sign-in is open and waits for the person.
    SigningIn,
}

impl SetupStep {
    /// The step as a fixed word, for logs and the wire.
    pub fn code(self) -> &'static str {
        match self {
            SetupStep::Installing => "installing",
            SetupStep::SigningIn => "signing_in",
        }
    }
}

/// Why a part of setting an AI up did not get through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupFailure {
    /// It could not be started at all.
    NotStarted,
    /// It ended and the AI still stands as before.
    Failed,
    /// It was stopped because it took too long.
    TookTooLong,
}

impl SetupFailure {
    /// The failure as a fixed word, for logs and the wire.
    pub fn code(self) -> &'static str {
        match self {
            SetupFailure::NotStarted => "not_started",
            SetupFailure::Failed => "failed",
            SetupFailure::TookTooLong => "took_too_long",
        }
    }
}

/// The part of a set-up that did not get through and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedSetup {
    /// The part that did not get through.
    pub step: SetupStep,
    /// Why it did not get through.
    pub why: SetupFailure,
}

/// One of the choices an AI offers a person in Settings, such as a model or an effort.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    /// The fixed word the AI knows the choice by.
    pub id: String,
    /// What a person reads for the choice.
    pub name: String,
}

/// The model and effort a person chose for the AI. `None` lets the AI choose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiChoice {
    /// The model to ask the AI to use.
    pub model: Option<String>,
    /// The effort to ask the AI to use.
    pub effort: Option<String>,
}

/// The AI's model and effort as chosen, with the choices its adapter offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    /// The chosen model's id, or `None` for the AI's own choice.
    pub model: Option<String>,
    /// The chosen effort's id, or `None` for the AI's own choice.
    pub effort: Option<String>,
    /// The models the adapter offers to choose from.
    pub models: Vec<Named>,
    /// The efforts the adapter offers to choose from.
    pub efforts: Vec<Named>,
    /// The id of the model the AI uses when none is chosen, when it says.
    pub default_model: Option<String>,
    /// The id of the effort the AI uses when none is chosen, when it says.
    pub default_effort: Option<String>,
}

/// What Settings shows about the AI, and the server's own package version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The AI's model and effort and the lists to choose from.
    pub ai: AiSettings,
    /// The server's own package version, such as `0.1.0`.
    pub version: String,
}

/// The page a person signs the AI in at, when the AI's program runs on another computer.
/// It has no `Debug` that prints the page, so that the link's state is never printed by
/// accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInPage {
    /// The page to open in the person's browser. It is always `https`.
    pub open: String,
    /// The port on the person's own computer the browser comes back to, when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<u16>,
    /// Another page for the same sign-in that ends by showing a code to paste, when there
    /// is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<String>,
}

impl fmt::Debug for SignInPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignInPage")
    }
}

/// How setting the AI up stands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSetup {
    /// Whether Blank can install this AI by itself on this computer.
    pub can_install: bool,
    /// Whether Blank can start this AI's sign-in by itself.
    pub can_sign_in: bool,
    /// The part that is under way now. `None` when no set-up is under way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<SetupStep>,
    /// What the last set-up did not get through. `None` when the last one got through, was
    /// stopped by the person, or there was none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<FailedSetup>,
    /// The page the AI's sign-in waits at, when its program runs on another computer and
    /// the sign-in waits for the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<SignInPage>,
}
