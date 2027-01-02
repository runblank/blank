//! Asks a named AI for one thing on a workspace folder, follows the turn and prints how the
//! AI stands, how it went and what waits on Today.

use std::{
    path::PathBuf,
    process::ExitCode,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Context;
use blank_client::{Connection, LocalServer, Notices, Setup};
use blank_core::{AiStanding, AiState, Turn, TurnState};
use blank_protocol::{Ask, Halt, Nothing, Notice, Status, WorkspacePhase, call};

/// How long the workspace may take to open. The first run on a computer downloads Postgres.
const OPEN_WAIT: Duration = Duration::from_secs(180);

/// How long to wait for the turn at most when no time is given, in seconds.
const DEFAULT_SECONDS: u64 = 300;

/// How long a turn may take to end after it was told to stop.
const STOP_WAIT: Duration = Duration::from_secs(30);

/// The most characters what a waiting row says is printed with.
const MOST_SAID: usize = 200;

/// How to call the program, printed when the arguments are not as it takes them.
const USAGE: &str = "usage: cargo run -q -p blank_server --example say -- <agent> <folder> \
                     <words> [<seconds>] [<conversation>]";

/// What the program was asked to do.
struct Invocation {
    /// The AI's name as the server knows it.
    agent: String,
    /// The workspace folder, which is kept.
    folder: PathBuf,
    /// What to ask, as one argument.
    words: String,
    /// How long to wait for the turn at most, in seconds.
    seconds: u64,
    /// The conversation to go on in, or `None` to start a new one.
    conversation: Option<i64>,
}

/// What of a turn was already printed, so nothing is printed twice.
#[derive(Default)]
struct Shown {
    /// Whether `waiting` was printed.
    waiting: bool,
    /// What the turn was doing when it was last printed, if it was.
    activity: Option<Option<String>>,
}

impl Shown {
    /// Prints a turn as it is now, when it says something new about it.
    fn show(&mut self, turn: &Turn) {
        match turn.state {
            TurnState::Queued => {
                if !self.waiting {
                    println!("waiting");
                    self.waiting = true;
                }
            }
            TurnState::Running => {
                if self.activity.as_ref() != Some(&turn.activity) {
                    match &turn.activity {
                        Some(activity) => println!("working: {activity}"),
                        None => println!("working"),
                    }
                    self.activity = Some(turn.activity.clone());
                }
            }
            TurnState::Completed | TurnState::Stopped | TurnState::Failed => {}
        }
    }
}

fn main() -> ExitCode {
    // The check starts this same program again as the server.
    if let Some(ended) = blank_server::run_if_asked() {
        return ended;
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 || args.len() > 5 {
        println!("{USAGE}");
        return ExitCode::FAILURE;
    }
    let seconds = match args.get(3) {
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) => seconds,
            Err(_) => {
                println!("FAIL say: the seconds must be a whole number");
                return ExitCode::FAILURE;
            }
        },
        None => DEFAULT_SECONDS,
    };
    let conversation = match args.get(4) {
        Some(text) => match text.parse::<i64>() {
            Ok(conversation) => Some(conversation),
            Err(_) => {
                println!("FAIL say: the conversation must be a whole number");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    let invocation = Invocation {
        agent: args[0].clone(),
        folder: PathBuf::from(&args[1]),
        words: args[2].clone(),
        seconds,
        conversation,
    };
    match run(invocation) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            println!("FAIL say: {}", one_line(&format!("{error:#}")));
            ExitCode::FAILURE
        }
    }
}

/// Starts the server on the folder, asks for one thing, follows the turn, reads Today and
/// stops the server. Gives whether the turn completed.
fn run(invocation: Invocation) -> anyhow::Result<bool> {
    let program = std::env::current_exe().context("find this program")?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .context("start a runtime to wait on")?;

    let mut server = LocalServer::start(&program, setup(&invocation))?;
    let (link, mut notices) = server.connect()?;
    let asked = runtime.block_on(one_turn(&link, &mut notices, &invocation));
    drop(link);
    let stopped = server.stop();
    let completed = asked?;
    anyhow::ensure!(stopped, "the Blank server did not stop in time");
    Ok(completed)
}

/// Waits for the workspace to open, asks for one thing, follows the turn, and prints Today.
/// Gives whether the turn completed.
async fn one_turn(
    link: &Connection,
    notices: &mut Notices,
    invocation: &Invocation,
) -> anyhow::Result<bool> {
    let status = tokio::time::timeout(OPEN_WAIT, opened(link, notices))
        .await
        .context("the workspace did not open in time")??;
    // What the server said while the workspace opened is not about a turn.
    while notices.try_recv().is_ok() {}
    let ai = match status.ai {
        Some(ai) => ai,
        None => link
            .call::<call::Look>(Nothing {})
            .await?
            .ai
            .context("the server did not say how the AI stands")?,
    };
    println!("ai: {}", standing_line(&ai));

    let asked = link
        .call::<call::Say>(Ask {
            request: request_id(),
            text: invocation.words.clone(),
            context: Vec::new(),
            thread: invocation.conversation,
            spoken: false,
        })
        .await?;
    println!("asked: turn {}, conversation {}", asked.turn, asked.thread);

    let mut shown = Shown::default();
    let turn = match tokio::time::timeout(
        Duration::from_secs(invocation.seconds),
        follow(notices, asked.turn, &mut shown),
    )
    .await
    {
        Ok(turn) => turn?,
        Err(_) => {
            link.call::<call::Stop>(Halt { turn: asked.turn }).await?;
            println!("gave up after {} s", invocation.seconds);
            match tokio::time::timeout(STOP_WAIT, follow(notices, asked.turn, &mut shown)).await {
                Ok(turn) => turn?,
                Err(_) => anyhow::bail!("the turn did not end after it was told to stop"),
            }
        }
    };

    match turn.state {
        TurnState::Completed => println!("completed"),
        TurnState::Stopped => println!("stopped"),
        TurnState::Failed => match turn.failure {
            Some(failure) => println!("failed: {}", failure.code()),
            None => println!("failed"),
        },
        TurnState::Queued | TurnState::Running => {}
    }
    if let Some(words) = turn.summary.as_deref().or(turn.error.as_deref()) {
        println!("{words}");
    }

    let today = link.call::<call::Today>(Nothing {}).await?;
    let waiting: Vec<_> = today.items.iter().filter(|item| item.asks()).collect();
    println!("Today: {} waiting", waiting.len());
    for item in waiting {
        let says = flat(&item.plan);
        if says.is_empty() {
            println!("- {}", item.name);
        } else {
            println!("- {}: {}", item.name, clip(&says, MOST_SAID));
        }
    }
    Ok(turn.state == TurnState::Completed)
}

/// How the AI stands as one line says it: `Claude Code: ready, version 2.1.348`, or the
/// state in words, without a version when there is none.
fn standing_line(ai: &AiStanding) -> String {
    let state = match ai.state {
        AiState::Ready => "ready",
        AiState::NotSignedIn => "not signed in",
        AiState::NotInstalled => "not installed",
        AiState::Unknown => "unknown",
    };
    match ai.version.as_deref() {
        Some(version) if !version.is_empty() => format!("{}: {state}, version {version}", ai.name),
        _ => format!("{}: {state}", ai.name),
    }
}

/// A new id for this request, so asking again does not give an earlier turn back.
fn request_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("say-{}-{nanos}", std::process::id())
}

/// Reads what the server says until the turn is over, printing how it is going as it
/// changes, and gives it as it was told then.
async fn follow(notices: &mut Notices, turn: i64, shown: &mut Shown) -> anyhow::Result<Turn> {
    loop {
        match notices.recv().await {
            Some(Notice::Status(status)) => {
                let Some(now) = status.turns.iter().find(|known| known.id == turn).cloned() else {
                    continue;
                };
                if now.state.is_over() {
                    return Ok(now);
                }
                shown.show(&now);
            }
            Some(
                Notice::Changed
                | Notice::Picture(_)
                | Notice::Mail(_)
                | Notice::WhatsApp(_)
                | Notice::Scheduled,
            ) => {}
            None => anyhow::bail!("the connection closed while the turn was followed"),
        }
    }
}

/// Asks where the server stands, and waits while it says the workspace is still opening.
async fn opened(link: &Connection, notices: &mut Notices) -> anyhow::Result<Status> {
    let mut status = link.call::<call::Status>(Nothing {}).await?;
    while status.workspace == WorkspacePhase::Opening {
        match notices.recv().await {
            Some(Notice::Status(next)) => status = *next,
            Some(
                Notice::Changed
                | Notice::Picture(_)
                | Notice::Mail(_)
                | Notice::WhatsApp(_)
                | Notice::Scheduled,
            ) => {}
            None => anyhow::bail!("the connection closed while the workspace was opening"),
        }
    }
    match &status.workspace {
        WorkspacePhase::Open => Ok(status),
        WorkspacePhase::Failed { reason } => {
            anyhow::bail!("the workspace could not be opened: {reason}")
        }
        WorkspacePhase::Opening => anyhow::bail!("the workspace did not open"),
    }
}

/// What a server is started with: the folder and the named AI.
fn setup(invocation: &Invocation) -> Setup {
    Setup {
        state_dir: Some(invocation.folder.clone()),
        agent: Some(invocation.agent.clone()),
        ..Setup::default()
    }
}

/// `text` with any line breaks turned into spaces, so an error stays on one line.
fn one_line(text: &str) -> String {
    text.lines().collect::<Vec<_>>().join(" ")
}

/// Looked-up text on one line: every kind of line break becomes a space.
fn flat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            '\n' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// The first `most` characters of `text`, ending in `...` when any were cut.
fn clip(text: &str, most: usize) -> String {
    let mut chars = text.chars();
    let kept: String = chars.by_ref().take(most).collect();
    if chars.next().is_some() {
        format!("{kept}...")
    } else {
        kept
    }
}
