//! Running an AI for Blank. Every AI has an adapter here that knows how to start it, hand
//! it a request and tell how the request goes. The rest of Blank sees only a [`Session`].

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use blank_core::{AiStanding, AiState, Named};

mod claude;
#[cfg(unix)]
mod claude_setup;
mod codex;
mod codex_wire;
mod http;
mod programs;
mod scripted;
mod session;
mod setup;
#[cfg(windows)]
mod windows;

pub use programs::{ai_folder, run_as};
pub use session::{Ending, Event, How, Session, Start, Tools, TurnInput};
pub use setup::page::{Handback, Refused, links_in_line};
pub use setup::sign_in_until_with_page;
pub use setup::{Offers, SetupEnd, install_until, offers, sign_in_until};

/// The name of the stand-in for an AI. It follows a script and reaches no real AI.
pub const SCRIPTED: &str = "scripted";

/// The name of the stand-in for an AI that is not set up yet. It begins as not installed and
/// both parts of its set-up work.
pub const SCRIPTED_FRESH: &str = "scripted_fresh";

/// The name of Claude Code, run as an AI on this computer.
pub const CLAUDE: &str = "claude";

/// The name of Codex, OpenAI's program, run as an AI on this computer.
pub const CODEX: &str = "codex";

/// The AIs a person can choose from, by the names of their adapters, in the order offered.
pub const OFFERED: [&str; 2] = [CLAUDE, CODEX];

/// The models and efforts an AI lets a person choose for a request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// The models it offers.
    pub models: Vec<Named>,
    /// The efforts it offers.
    pub efforts: Vec<Named>,
    /// The id of the model it uses when none is chosen, when it says.
    pub default_model: Option<String>,
    /// The id of the effort it uses when none is chosen, when it says.
    pub default_effort: Option<String>,
}

/// The models and efforts the AI named `agent` offers. An AI this copy of Blank cannot run,
/// or one that offers no choice, gives two empty lists.
pub fn choices(agent: &str) -> Choices {
    if setup::is_fresh(agent) {
        return scripted::choices();
    }
    match agent {
        SCRIPTED => scripted::choices(),
        CLAUDE => claude::choices(),
        CODEX => codex::choices(),
        _ => Choices::default(),
    }
}

/// Tells a look at how an AI stands, or a part of setting it up, to give up. Clones share
/// the same word.
#[derive(Clone, Debug, Default)]
pub struct LookStop {
    stopped: Arc<AtomicBool>,
}

impl LookStop {
    /// A stop that has not been told to give up yet.
    pub fn new() -> LookStop {
        LookStop::default()
    }

    /// Tells a look, or a part of a set-up, that is under way to give up. One told before it
    /// starts starts no program.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    /// Whether a look, or a part of a set-up, was told to give up.
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

/// Says how the AI named `agent` stands on this computer, without opening a session or
/// asking an AI model anything. `None` for an AI this copy of Blank cannot run. When
/// `program` is given, the adapter looks at that program instead of the one it would
/// normally find. Blocks, so it is not for a runtime's own threads.
pub fn standing(agent: &str, program: Option<&Path>) -> Option<AiStanding> {
    standing_until(agent, program, &LookStop::new())
}

/// Says how the AI named `agent` stands on this computer, like [`standing`], but gives up
/// when `stop` says so and then gives `None`. Blocks, so it is not for a runtime's own
/// threads.
pub fn standing_until(agent: &str, program: Option<&Path>, stop: &LookStop) -> Option<AiStanding> {
    if stop.stopped() {
        return None;
    }
    if let Some(standing) = setup::fresh_standing(agent) {
        return Some(standing);
    }
    match agent {
        SCRIPTED => Some(AiStanding {
            adapter: SCRIPTED.to_string(),
            name: scripted::NAME.to_string(),
            state: AiState::Ready,
            version: None,
            sign_in: None,
            setup_page: None,
        }),
        CLAUDE => claude::standing(program, stop),
        crate::CODEX => setup::codex::standing(program, stop),
        _ => None,
    }
}

/// Opens a session with the AI named `agent`. `None` for an AI this copy of Blank cannot
/// run. The session works on a task of its own, so this must be called on a Tokio runtime.
pub fn open(agent: &str, start: Start) -> Option<Session> {
    if setup::is_fresh(agent) {
        return Some(scripted::open(start));
    }
    match agent {
        SCRIPTED => Some(scripted::open(start)),
        CLAUDE => Some(claude::open(start)),
        CODEX => Some(codex::open(start)),
        _ => None,
    }
}
