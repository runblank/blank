//! The adapter for Claude Code: it starts the program a person installed, hands it one
//! request at a time over pipes and tells how each request goes.

use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use blank_core::{AiStanding, AiState, Named, TurnFailure};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{
    LookStop,
    session::{Command as Job, Ending, Event, How, Session, Start, TurnInput, Wires},
};

/// Claude Code's name as a person knows it.
pub(crate) const NAME: &str = "Claude Code";

/// How long what Claude Code said about its models holds before it is asked again.
const CHOICES_HOLD: Duration = Duration::from_secs(10 * 60);

/// How much of what Claude Code says about its models is read at most, in bytes.
const CHOICES_OUTPUT: usize = 1024 * 1024;

/// What Claude Code last said about its models and efforts, and when.
static LEARNED: Mutex<Option<(Instant, crate::Choices)>> = Mutex::new(None);

/// The models and efforts Claude Code offers, read from Claude Code itself. Gives empty
/// lists when it is not found or does not answer in time. No AI model is asked anything.
/// Blocks, and may take a few seconds.
pub(crate) fn choices() -> crate::Choices {
    if let Some((at, known)) = &*learned()
        && at.elapsed() < CHOICES_HOLD
    {
        return known.clone();
    }
    let (fresh, signed_in) = ask_choices().unwrap_or_default();
    if signed_in && !fresh.models.is_empty() {
        *learned() = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

/// What Claude Code last said about its models and efforts.
fn learned() -> MutexGuard<'static, Option<(Instant, crate::Choices)>> {
    LEARNED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts Claude Code, greets it and reads the models in its answer and the effort it is set
/// to use, and whether somebody is
/// signed in: only then does it name each model's version.
fn ask_choices() -> Option<(crate::Choices, bool)> {
    let path = find_program(None)?;
    let hello = json!({
        "type": "control_request",
        "request_id": "models",
        "request": {"subtype": "initialize"},
    });
    let settings = json!({
        "type": "control_request",
        "request_id": "settings",
        "request": {"subtype": "get_settings"},
    });
    let args = [
        "-p",
        "--output-format",
        "stream-json",
        "--input-format",
        "stream-json",
        "--verbose",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
    ];
    let answer = ask_with_input(
        &path,
        &args,
        Some(format!("{hello}\n{settings}\n")),
        CHOICES_OUTPUT,
        LOOK_WAIT,
        &LookStop::new(),
    )?;
    let reply = |id: &str| {
        answer
            .output
            .lines()
            .find_map(|line| match read_control(line, id) {
                Some(Reply::Success(response)) => Some(response),
                _ => None,
            })
    };
    let greeting = reply("models")?;
    let mut choices = choices_in(&greeting);
    choices.default_effort = reply("settings").and_then(|settings| {
        settings
            .pointer("/applied/effort")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    Some((choices, !signed_out(&greeting)))
}

/// Whether Claude Code's answer to a greeting says that nobody is signed in.
fn signed_out(response: &Value) -> bool {
    response
        .pointer("/account/tokenSource")
        .and_then(Value::as_str)
        == Some("none")
}

/// The models and efforts in Claude Code's answer to a greeting, in its own order and by its
/// own names. Its older models, which it marks `overflow`, are left out. Its `default` is no
/// model of its own: it says which of the others is used when none is chosen.
fn choices_in(response: &Value) -> crate::Choices {
    let mut choices = crate::Choices::default();
    let models = response.get("models").and_then(Value::as_array);
    let resolved = |model: &Value| {
        model
            .get("resolvedModel")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let default = models
        .into_iter()
        .flatten()
        .find(|model| model.get("value").and_then(Value::as_str) == Some("default"))
        .and_then(resolved);
    for model in models.into_iter().flatten() {
        let (Some(id), Some(name)) = (
            model.get("value").and_then(Value::as_str),
            model.get("displayName").and_then(Value::as_str),
        ) else {
            continue;
        };
        if id == "default" || model.get("overflow").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        choices.models.push(Named {
            id: id.to_string(),
            name: name.to_string(),
        });
        if default.is_some() && choices.default_model.is_none() && resolved(model) == default {
            choices.default_model = Some(id.to_string());
        }
        let efforts = model.get("supportedEffortLevels").and_then(Value::as_array);
        for effort in efforts.into_iter().flatten().filter_map(Value::as_str) {
            if !choices.efforts.iter().any(|known| known.id == effort) {
                choices.efforts.push(Named {
                    id: effort.to_string(),
                    name: capitalized(effort),
                });
            }
        }
    }
    choices
}

/// `word` with a capital first letter, as Claude Code's efforts are shown.
fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + letters.as_str()
    })
}

/// Whether Claude Code offers `id` among the choices `of` picks. Holds for any until Claude
/// Code has said what it offers.
fn still_offered(id: &str, of: impl Fn(&crate::Choices) -> &[Named]) -> bool {
    learned()
        .as_ref()
        .is_none_or(|(_, choices)| of(choices).iter().any(|known| known.id == id))
}

/// The line a person types in a terminal to sign in to Claude Code.
const SIGN_IN: &str = "claude auth login";

/// The address of the web page that tells how to install Claude Code.
const SETUP_PAGE: &str = "https://code.claude.com/docs/en/setup";

/// How long a command that tells how Claude Code stands may take.
const LOOK_WAIT: Duration = Duration::from_secs(10);

/// How much of such a command's output is read at most, in bytes.
const LOOK_OUTPUT: usize = 16 * 1024;

/// How often the adapter checks whether such a command has ended.
const LOOK_STEP: Duration = Duration::from_millis(5);

/// How long the reader of such a command gets to see its end after the program was killed.
const LOOK_GRACE: Duration = Duration::from_millis(500);

/// How long the program may take to answer a control request.
const CONTROL_WAIT: Duration = Duration::from_secs(60);

/// How long the program may take to say its first line for a request.
const ANSWER_WAIT: Duration = Duration::from_secs(15);

/// How long the program may take to end by itself once its input is closed.
const END_WAIT: Duration = Duration::from_secs(5);

/// How far apart the program's signs of life are told to the session.
const LIFE_WAIT: Duration = Duration::from_secs(1);

/// How long the thread that waits for a program to end rests between checks, so it wakes no
/// more than five times a second.
const WATCH_WAIT: Duration = Duration::from_millis(200);

/// The words a failed request says when the program ended before its result.
const STOPPED: &str = "Claude Code stopped before it finished.";

/// The words a failed request says when the program gave no line back in time.
const NO_ANSWER: &str = "Claude Code did not answer.";

/// The words a failed request says when the program is not installed.
const NOT_INSTALLED: &str = "Claude Code is not installed on this computer.";

/// The words a failed request says when the program could not be started.
const NOT_STARTED: &str = "Claude Code could not be started.";

/// The words a failed request says when the program did not get through its start.
const DID_NOT_START: &str = "Claude Code did not start.";

/// The words a failed request say when nobody is signed in at the start.
const NOT_SIGNED_IN: &str = "Claude Code is not signed in on this computer.";

/// The words a failed request says when the tools cannot be reached.
const TOOLS_UNREACHABLE: &str = "Claude Code could not reach Blank's tools.";

/// The words a failed request says when the program gave no words of its own.
const COULD_NOT_DO: &str = "Claude Code could not do this.";

/// The variables of an enclosing Claude Code session, which must not reach the program.
pub(crate) const STRIPPED: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_AGENT_SDK_VERSION",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS",
    "CLAUDE_CODE_TASK_LIST_ID",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
];

/// How the program is doing with a control request.
enum Reply {
    /// It answered with success and this object.
    Success(Value),
    /// It answered with an error.
    Error,
    /// It gave no answer in time, or ended.
    Failed,
    /// The person stopped the request while the program was starting.
    Stopped,
    /// Whoever held the session let go of it.
    Gone,
}

/// How the program got through its start.
enum Greet {
    /// It answered like a signed-in program with its tools set.
    Ready,
    /// Nobody is signed in.
    NotSignedIn,
    /// Its tools could not be reached.
    ToolsUnreachable,
    /// It did not get through its start.
    Failed,
    /// The person stopped the request while the program was starting.
    Stopped,
    /// Whoever held the session let go of it.
    Gone,
}

/// How the program was started for a request.
enum StartResult {
    /// It is running and ready for the request.
    Ready,
    /// It did not get through its start, and may be tried again.
    DidNotStart,
    /// It could not be started.
    Failed(Ending),
    /// The person stopped the request while the program was starting.
    Stopped,
    /// Whoever held the session let go of it.
    Gone,
}

/// What happened while no request was under way.
enum Between {
    /// A command arrived from the session.
    Command(Job),
    /// The program ended or its output did.
    ProgramGone,
    /// Whoever held the session let go of it.
    Gone,
}

/// How a request ended.
enum Underway {
    /// The request is over with this ending.
    Ended(Ending),
    /// Whoever held the session let go of it.
    Gone,
}

/// How one attempt at a request ended.
enum Attempt {
    /// The attempt ended with this ending.
    Ended(Ending),
    /// The program gave no line back in time.
    NoLine,
    /// Whoever held the session let go of it.
    Gone,
}

/// Says how Claude Code stands on this computer, without opening a session or asking an AI
/// model anything. `program` names the program to look at instead of the real one. Gives
/// `None` when `stop` tells it to give up. Blocks.
pub(crate) fn standing(program: Option<&Path>, stop: &LookStop) -> Option<AiStanding> {
    if stop.stopped() {
        return None;
    }
    let Some(path) = find_program(program) else {
        return Some(standing_of(AiState::NotInstalled, None));
    };
    let version = version_of(&path, stop);
    if stop.stopped() {
        return None;
    }
    let state = sign_in_of(&path, stop);
    if stop.stopped() {
        return None;
    }
    Some(standing_of(state, version))
}

/// The standing of Claude Code with this state and version.
fn standing_of(state: AiState, version: Option<String>) -> AiStanding {
    AiStanding {
        adapter: crate::CLAUDE.to_string(),
        name: NAME.to_string(),
        state,
        version,
        sign_in: Some(SIGN_IN.to_string()),
        setup_page: Some(SETUP_PAGE.to_string()),
    }
}

/// The version Claude Code's program says, when it says one and ends cleanly.
fn version_of(path: &Path, stop: &LookStop) -> Option<String> {
    let answer = ask(path, &["--version"], LOOK_WAIT, stop)?;
    if !answer.success {
        return None;
    }
    answer.output.split_whitespace().next().map(str::to_string)
}

/// How the sign-in stands from what Claude Code prints for `auth status --json`. Only
/// `loggedIn` is read, whatever the exit code was, and nothing else is kept.
fn sign_in_of(path: &Path, stop: &LookStop) -> AiState {
    let Some(answer) = ask(path, &["auth", "status", "--json"], LOOK_WAIT, stop) else {
        return AiState::Unknown;
    };
    let Ok(value) = serde_json::from_str::<Value>(answer.output.trim()) else {
        return AiState::Unknown;
    };
    match value.get("loggedIn").and_then(Value::as_bool) {
        Some(true) => AiState::Ready,
        Some(false) => AiState::NotSignedIn,
        None => AiState::Unknown,
    }
}

/// What a command that tells how Claude Code stands said: whether it ended cleanly, and
/// what it printed on standard output, read up to a small fixed amount.
struct Answer {
    success: bool,
    output: String,
}

/// Runs one command that tells how Claude Code stands, with the environment Claude Code
/// is started with, and gives what it said when it ended within `wait`. Kills and reaps
/// the program when it takes too long, prints too much, or `stop` tells it to give up.
/// Blocks.
fn ask(path: &Path, args: &[&str], wait: Duration, stop: &LookStop) -> Option<Answer> {
    ask_with_input(path, args, None, LOOK_OUTPUT, wait, stop)
}

/// Runs a command like [`ask`], hands it `input` on standard input when there is any, and
/// reads up to `most` bytes of what it prints.
fn ask_with_input(
    path: &Path,
    args: &[&str],
    input: Option<String>,
    most: usize,
    wait: Duration,
    stop: &LookStop,
) -> Option<Answer> {
    if stop.stopped() {
        return None;
    }
    let mut command = Command::new(path);
    command.args(args);
    for name in STRIPPED {
        command.env_remove(name);
    }
    crate::setup::hide_console(&mut command);
    #[cfg(windows)]
    crate::setup::add_program_folder(&mut command, path);
    let mut child = crate::programs::start(
        command,
        crate::programs::Pipes {
            stdin: if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            },
            stdout: Stdio::piped(),
            stderr: Stdio::null(),
        },
    )
    .ok()?;
    let Some(mut stdout) = child.stdout() else {
        child.end();
        return None;
    };
    if let (Some(input), Some(mut stdin)) = (input, child.stdin()) {
        // A program that ended already cannot be written to; its missing answer tells that.
        let _ = stdin.write_all(input.as_bytes());
    }
    let (said, heard) = std::sync::mpsc::channel::<Option<String>>();
    let reader = std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0u8; 1024];
        let read = loop {
            match stdout.read(&mut chunk) {
                Ok(0) => break Some(String::from_utf8_lossy(&kept).into_owned()),
                Ok(n) => {
                    if kept.len() + n > most {
                        break None;
                    }
                    kept.extend_from_slice(&chunk[..n]);
                }
                Err(_) => break None,
            }
        };
        let _ = said.send(read);
    });

    let deadline = Instant::now() + wait;
    let mut status = None;
    let mut output: Option<Option<String>> = None;
    let mut over_limit = false;
    loop {
        if stop.stopped() {
            child.end();
            // Leave the thread that reads the output to end by itself when the output
            // closes. Joining it could wait forever if the program left a child behind.
            return None;
        }
        if output.is_none() {
            match heard.try_recv() {
                Ok(read) => {
                    over_limit = read.is_none();
                    output = Some(read);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    over_limit = true;
                    output = Some(None);
                }
            }
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(done)) => status = Some(done),
                Ok(None) => {}
                Err(_) => {
                    child.end();
                    break;
                }
            }
        }
        if over_limit {
            child.end();
            let _ = reader.join();
            return None;
        }
        if status.is_some() && output.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(LOOK_STEP);
    }
    child.end();
    if stop.stopped() {
        // Leave the thread that reads the output to end by itself when the output closes.
        // Joining it could wait forever if the program left a child behind.
        return None;
    }
    if output.is_none()
        && let Ok(read) = heard.recv_timeout(LOOK_GRACE)
    {
        output = Some(read);
    }
    if output.is_some() {
        let _ = reader.join();
    }
    let status = status?;
    let output = output.flatten()?;
    Some(Answer {
        success: status.success(),
        output,
    })
}

/// Opens a session with Claude Code.
pub(crate) fn open(start: Start) -> Session {
    let (session, wires) = Session::pair();
    tokio::spawn(run(start, wires));
    session
}

/// Takes one request after another until the session is let go of or the program ends.
async fn run(start: Start, wires: Wires) {
    let Wires {
        mut commands,
        events,
    } = wires;
    let known_name = start.session.clone();
    let mut adapter = Adapter {
        start,
        program: None,
        known_name,
        first_turn: true,
        alive: None,
        events,
    };
    loop {
        let command = if adapter.program.is_some() {
            match adapter.between(&mut commands).await {
                Between::Command(command) => Some(command),
                Between::ProgramGone | Between::Gone => {
                    adapter.end_program().await;
                    return;
                }
            }
        } else {
            match commands.recv().await {
                Some(command) => Some(command),
                None => {
                    adapter.end_program().await;
                    return;
                }
            }
        };
        let Some(command) = command else {
            adapter.end_program().await;
            return;
        };
        match command {
            Job::Interrupt => {}
            Job::Turn(input) => match adapter.turn(input, &mut commands).await {
                Underway::Gone => {
                    adapter.end_program().await;
                    return;
                }
                Underway::Ended(ending) => {
                    if ending.reusable {
                        if adapter.events.send(Event::Ended(ending)).is_err() {
                            adapter.end_program().await;
                            return;
                        }
                    } else {
                        adapter.end_program().await;
                        drop(commands);
                        let _ = adapter.events.send(Event::Ended(ending));
                        return;
                    }
                }
            },
        }
    }
}

/// One session's adapter: the program it runs and what the session was opened with.
struct Adapter {
    start: Start,
    program: Option<Program>,
    /// The conversation name the session already knows, if any.
    known_name: Option<String>,
    /// Whether no request has been taken yet.
    first_turn: bool,
    /// When the program's last sign of life was told to the session.
    alive: Option<Instant>,
    events: mpsc::UnboundedSender<Event>,
}

impl Adapter {
    /// Waits between requests: for a command, or for the program to end.
    async fn between(&mut self, commands: &mut mpsc::UnboundedReceiver<Job>) -> Between {
        let Some(program) = self.program.as_mut() else {
            return Between::ProgramGone;
        };
        if program.gone {
            return Between::ProgramGone;
        }
        loop {
            tokio::select! {
                command = commands.recv() => {
                    return match command {
                        Some(command) => Between::Command(command),
                        None => Between::Gone,
                    };
                }
                _ = program.exited.recv(), if !program.gone => {
                    program.gone = true;
                    return Between::ProgramGone;
                }
                line = program.lines.recv() => {
                    if line.is_none() {
                        return Between::ProgramGone;
                    }
                }
            }
        }
    }

    /// Works on one request and tells how it ends. A conversation that is picked up may be
    /// started anew once, without `--resume`, when its program does not get through its start
    /// or gives no line back in time.
    async fn turn(
        &mut self,
        input: TurnInput,
        commands: &mut mpsc::UnboundedReceiver<Job>,
    ) -> Underway {
        let first_request = self.first_turn;
        self.first_turn = false;
        let mut resume = if first_request {
            self.start.session.clone()
        } else {
            None
        };
        let mut may_restart = first_request && self.start.session.is_some();
        loop {
            if self.program.is_none() {
                match self.start_program(resume.clone(), commands).await {
                    StartResult::Ready => {}
                    StartResult::Gone => return Underway::Gone,
                    StartResult::Failed(ending) => return Underway::Ended(ending),
                    StartResult::Stopped => {
                        return Underway::Ended(Ending {
                            how: How::Stopped,
                            words: None,
                            reusable: false,
                        });
                    }
                    StartResult::DidNotStart => {
                        if may_restart {
                            may_restart = false;
                            resume = None;
                            continue;
                        }
                        return Underway::Ended(failed_closed(TurnFailure::Agent, DID_NOT_START));
                    }
                }
            }
            match self.ask(&input, commands).await {
                Attempt::Ended(ending) => return Underway::Ended(ending),
                Attempt::Gone => return Underway::Gone,
                Attempt::NoLine => {
                    if may_restart {
                        may_restart = false;
                        self.end_program().await;
                        resume = None;
                        continue;
                    }
                    return Underway::Ended(failed_closed(TurnFailure::Agent, NO_ANSWER));
                }
            }
        }
    }

    /// Finds, starts and greets the program. Leaves it in `self` when it is ready.
    async fn start_program(
        &mut self,
        resume: Option<String>,
        commands: &mut mpsc::UnboundedReceiver<Job>,
    ) -> StartResult {
        self.known_name = resume.clone();
        let Some(path) = find_program(self.start.program.as_deref()) else {
            return StartResult::Failed(failed_closed(TurnFailure::NotInstalled, NOT_INSTALLED));
        };
        if let Some(folder) = &self.start.folder
            && crate::programs::ensure_folder(folder).is_err()
        {
            return StartResult::Failed(failed_closed(TurnFailure::Agent, NOT_STARTED));
        }
        let mut command = Command::new(&path);
        command.args(arguments(&self.start, resume.as_deref()));
        if let Some(folder) = &self.start.folder {
            command.current_dir(folder);
        }
        for name in STRIPPED {
            command.env_remove(name);
        }
        crate::setup::hide_console(&mut command);
        #[cfg(windows)]
        crate::setup::add_program_folder(&mut command, &path);
        let mut running = match crate::programs::start(
            command,
            crate::programs::Pipes {
                stdin: Stdio::piped(),
                stdout: Stdio::piped(),
                stderr: Stdio::null(),
            },
        ) {
            Ok(running) => running,
            Err(_) => return StartResult::Failed(failed_closed(TurnFailure::Agent, NOT_STARTED)),
        };
        let (Some(stdin), Some(stdout)) = (running.stdin(), running.stdout()) else {
            running.end();
            return StartResult::Failed(failed_closed(TurnFailure::Agent, NOT_STARTED));
        };
        let mut program = Program::start(running, stdin, stdout);
        match greet(&mut program, &self.start, commands).await {
            Greet::Ready => {
                self.program = Some(program);
                StartResult::Ready
            }
            Greet::NotSignedIn => {
                shutdown(program, END_WAIT).await;
                StartResult::Failed(failed_closed(TurnFailure::NotSignedIn, NOT_SIGNED_IN))
            }
            Greet::ToolsUnreachable => {
                shutdown(program, END_WAIT).await;
                StartResult::Failed(failed_closed(TurnFailure::Agent, TOOLS_UNREACHABLE))
            }
            Greet::Failed => {
                shutdown(program, END_WAIT).await;
                StartResult::DidNotStart
            }
            Greet::Stopped => {
                shutdown(program, Duration::ZERO).await;
                StartResult::Stopped
            }
            Greet::Gone => {
                shutdown(program, END_WAIT).await;
                StartResult::Gone
            }
        }
    }

    /// Hands the program one request and waits for its result.
    async fn ask(
        &mut self,
        input: &TurnInput,
        commands: &mut mpsc::UnboundedReceiver<Job>,
    ) -> Attempt {
        let Some(mut program) = self.program.take() else {
            return Attempt::Ended(failed_closed(TurnFailure::Agent, STOPPED));
        };
        let outcome = self.ask_with(&mut program, input, commands).await;
        self.program = Some(program);
        outcome
    }

    /// Sends the request and reads the program's lines until the request ends.
    async fn ask_with(
        &mut self,
        program: &mut Program,
        input: &TurnInput,
        commands: &mut mpsc::UnboundedReceiver<Job>,
    ) -> Attempt {
        let uuid = new_uuid();
        let _ = self.events.send(Event::Activity("think".to_string()));
        let mut last_activity = Some("think".to_string());
        let line = json!({
            "type": "user",
            "message": {"role": "user", "content": prompt_text(input)},
            "parent_tool_use_id": null,
            "uuid": uuid,
        });
        let sent = program.send(line);
        if !sent && program.gone {
            return Attempt::Ended(failed_closed(TurnFailure::Agent, STOPPED));
        }
        let deadline = tokio::time::Instant::now() + ANSWER_WAIT;
        let mut answered = false;
        let mut stop_asked = false;
        let mut interrupt_written = false;
        let mut authentication_failed = false;
        let mut rate_limit = false;
        loop {
            if program.gone {
                return Attempt::Ended(failed_closed(TurnFailure::Agent, STOPPED));
            }
            tokio::select! {
                command = commands.recv() => match command {
                    None => return Attempt::Gone,
                    Some(Job::Interrupt) => {
                        stop_asked = true;
                        if !interrupt_written {
                            interrupt_written = true;
                            program.send(json!({
                                "type": "control_request",
                                "request_id": new_id(),
                                "request": {"subtype": "interrupt"},
                            }));
                        }
                    }
                    Some(Job::Turn(_)) => {}
                },
                _ = program.exited.recv(), if !program.gone => {
                    program.gone = true;
                    return Attempt::Ended(failed_closed(TurnFailure::Agent, STOPPED));
                },
                line = program.lines.recv() => match line {
                    None => return Attempt::Ended(failed_closed(TurnFailure::Agent, STOPPED)),
                    Some(line) => {
                        answered = true;
                        if let Some(ending) = self.hear(
                            &line,
                            &uuid,
                            stop_asked,
                            &mut authentication_failed,
                            &mut rate_limit,
                            &mut last_activity,
                        ) {
                            return Attempt::Ended(ending);
                        }
                    }
                },
                _ = tokio::time::sleep_until(deadline), if !answered => {
                    return Attempt::NoLine;
                }
            }
        }
    }

    /// Reads one line from the program, keeping what the session must be told.
    fn hear(
        &mut self,
        line: &str,
        request_uuid: &str,
        stop_asked: bool,
        authentication_failed: &mut bool,
        rate_limit: &mut bool,
        last_activity: &mut Option<String>,
    ) -> Option<Ending> {
        let now = Instant::now();
        if self
            .alive
            .is_none_or(|at| now.duration_since(at) >= LIFE_WAIT)
        {
            self.alive = Some(now);
            let _ = self.events.send(Event::Alive);
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return None;
        };
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match kind {
            "user" => {
                self.tell_activity(last_activity, "think");
            }
            "stream_event" => {
                let event = value.get("event");
                let started = event
                    .and_then(|event| event.get("type"))
                    .and_then(Value::as_str)
                    == Some("content_block_start");
                if started {
                    let block = event
                        .and_then(|event| event.pointer("/content_block/type"))
                        .and_then(Value::as_str);
                    let code = if block == Some("thinking") {
                        "think"
                    } else {
                        "write"
                    };
                    self.tell_activity(last_activity, code);
                }
            }
            "assistant" => match value.get("error").and_then(Value::as_str) {
                Some("authentication_failed") => *authentication_failed = true,
                Some("rate_limit") => *rate_limit = true,
                _ => {}
            },
            "result" => {
                if value.get("user_message_uuid").and_then(Value::as_str) != Some(request_uuid) {
                    return None;
                }
                if let Some(name) = value.get("session_id").and_then(Value::as_str) {
                    self.name(name);
                }
                return Some(result_ending(
                    &value,
                    stop_asked,
                    *authentication_failed,
                    *rate_limit,
                ));
            }
            _ => {}
        }
        if kind != "result"
            && let Some(name) = value.get("session_id").and_then(Value::as_str)
        {
            self.name(name);
        }
        None
    }

    /// Tells the session what Claude Code is doing when it differs from `last`.
    fn tell_activity(&self, last: &mut Option<String>, code: &str) {
        if last.as_deref() == Some(code) {
            return;
        }
        *last = Some(code.to_string());
        let _ = self.events.send(Event::Activity(code.to_string()));
    }

    /// Tells the conversation's name once, when it is not the one the session already knows.
    fn name(&mut self, name: &str) {
        if name.is_empty() || self.known_name.as_deref() == Some(name) {
            return;
        }
        self.known_name = Some(name.to_string());
        let _ = self.events.send(Event::Named(name.to_string()));
    }

    /// Ends the program and forgets it.
    async fn end_program(&mut self) {
        if let Some(program) = self.program.take() {
            shutdown(program, END_WAIT).await;
        }
    }
}

/// Greets a freshly started program: initialize, then the tools when there are any.
async fn greet(
    program: &mut Program,
    start: &Start,
    commands: &mut mpsc::UnboundedReceiver<Job>,
) -> Greet {
    let id = new_id();
    if !program.send(json!({
        "type": "control_request",
        "request_id": id,
        "request": {"subtype": "initialize"},
    })) {
        return Greet::Failed;
    }
    match await_control(program, &id, commands).await {
        Reply::Success(response) => {
            if signed_out(&response) {
                return Greet::NotSignedIn;
            }
        }
        Reply::Error | Reply::Failed => return Greet::Failed,
        Reply::Stopped => return Greet::Stopped,
        Reply::Gone => return Greet::Gone,
    }
    if let Some(tools) = &start.tools {
        let id = new_id();
        let authorization = format!("Bearer {}", tools.secret);
        if !program.send(json!({
            "type": "control_request",
            "request_id": id,
            "request": {
                "subtype": "mcp_set_servers",
                "servers": {
                    "blank": {
                        "type": "http",
                        "url": tools.url,
                        "headers": {"Authorization": authorization},
                    }
                }
            },
        })) {
            return Greet::Failed;
        }
        match await_control(program, &id, commands).await {
            Reply::Success(response) => {
                let added = response
                    .get("added")
                    .and_then(Value::as_array)
                    .is_some_and(|added| added.iter().any(|name| name.as_str() == Some("blank")));
                let error = response
                    .get("errors")
                    .and_then(Value::as_object)
                    .is_some_and(|errors| errors.contains_key("blank"));
                if !added || error {
                    return Greet::ToolsUnreachable;
                }
            }
            Reply::Error | Reply::Failed => return Greet::Failed,
            Reply::Stopped => return Greet::Stopped,
            Reply::Gone => return Greet::Gone,
        }
    }
    Greet::Ready
}

/// Waits for the program's answer to a control request with this id.
async fn await_control(
    program: &mut Program,
    id: &str,
    commands: &mut mpsc::UnboundedReceiver<Job>,
) -> Reply {
    let deadline = tokio::time::Instant::now() + CONTROL_WAIT;
    if program.gone {
        return Reply::Failed;
    }
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None => return Reply::Gone,
                Some(Job::Interrupt) => return Reply::Stopped,
                Some(Job::Turn(_)) => {}
            },
            _ = program.exited.recv(), if !program.gone => {
                program.gone = true;
                return Reply::Failed;
            },
            line = program.lines.recv() => match line {
                None => return Reply::Failed,
                Some(line) => {
                    if let Some(reply) = read_control(&line, id) {
                        return reply;
                    }
                }
            },
            _ = tokio::time::sleep_until(deadline) => return Reply::Failed,
        }
    }
}

/// Reads a control response for `id` from a line, when the line is one.
fn read_control(line: &str, id: &str) -> Option<Reply> {
    let value = serde_json::from_str::<Value>(line).ok()?;
    if value.get("type").and_then(Value::as_str) != Some("control_response") {
        return None;
    }
    let response = value.get("response")?;
    if response.get("request_id").and_then(Value::as_str) != Some(id) {
        return None;
    }
    match response.get("subtype").and_then(Value::as_str) {
        Some("success") => Some(Reply::Success(
            response.get("response").cloned().unwrap_or(Value::Null),
        )),
        Some("error") => Some(Reply::Error),
        _ => None,
    }
}

/// How a request ended from the `result` line about it.
fn result_ending(
    value: &Value,
    stop_asked: bool,
    authentication_failed: bool,
    rate_limit: bool,
) -> Ending {
    let is_error = value
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let text = value
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !is_error {
        return Ending {
            how: How::Completed,
            words: Some(text),
            reusable: true,
        };
    }
    if stop_asked {
        return Ending {
            how: How::Stopped,
            words: None,
            reusable: true,
        };
    }
    let status = value.get("api_error_status").and_then(Value::as_i64);
    let lowered = text.to_lowercase();
    if authentication_failed || lowered.contains("not logged in") || status == Some(401) {
        return Ending {
            how: How::Failed(TurnFailure::NotSignedIn),
            words: Some(text),
            reusable: false,
        };
    }
    if rate_limit
        || status == Some(429)
        || lowered.contains("usage limit")
        || lowered.contains("rate limit")
    {
        return Ending {
            how: How::Failed(TurnFailure::Limit),
            words: Some(text),
            reusable: true,
        };
    }
    let words = if text.is_empty() {
        COULD_NOT_DO.to_string()
    } else {
        text
    };
    Ending {
        how: How::Failed(TurnFailure::Agent),
        words: Some(words),
        reusable: true,
    }
}

/// The text a request hands the program.
pub(crate) fn prompt_text(input: &TurnInput) -> String {
    let view = input.view.trim();
    if view.is_empty() {
        input.said.clone()
    } else {
        format!("{view}\n\nThe person typed:\n{}", input.said)
    }
}

/// The arguments the program is started with.
fn arguments(start: &Start, resume: Option<&str>) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-p",
        "--output-format",
        "stream-json",
        "--input-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--permission-prompts",
        "none",
        "--allowedTools",
        "mcp__blank__*",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if !start.briefing.is_empty() {
        args.push(OsString::from("--system-prompt"));
        args.push(OsString::from(&start.briefing));
    }
    let chosen_model = start
        .model
        .as_deref()
        .filter(|model| still_offered(model, |choices| &choices.models))
        .map(OsString::from)
        .or_else(|| std::env::var_os("BLANK_CLAUDE_MODEL").filter(|model| !model.is_empty()));
    if let Some(model) = chosen_model {
        args.push(OsString::from("--model"));
        args.push(model);
    }
    if let Some(effort) = start
        .effort
        .as_deref()
        .filter(|effort| still_offered(effort, |choices| &choices.efforts))
    {
        args.push(OsString::from("--effort"));
        args.push(OsString::from(effort));
    }
    if let Some(name) = resume {
        args.push(OsString::from("--resume"));
        args.push(OsString::from(name));
    }
    args
}

/// Finds the program to start: the given one, or Claude Code on this computer.
pub(crate) fn find_program(program: Option<&Path>) -> Option<PathBuf> {
    if let Some(program) = program {
        return program.is_file().then(|| program.to_path_buf());
    }
    find_program_here()
}

/// Finds Claude Code in the folders this system's installers put it in.
#[cfg(windows)]
fn find_program_here() -> Option<PathBuf> {
    crate::windows::claude_program()
}

/// Finds Claude Code in the folders this system's installers put it in.
#[cfg(not(windows))]
fn find_program_here() -> Option<PathBuf> {
    if crate::programs::on_machine() {
        if let Some(path) = crate::programs::find_in_ai_home(
            "claude",
            &[".local/bin/claude", ".claude/local/claude"],
        ) {
            return Some(path);
        }
        return crate::programs::find_public("claude");
    }
    let mut folders: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        folders.extend(std::env::split_paths(&path));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        folders.push(home.join(".local/bin"));
        folders.push(home.join(".claude/local"));
    }
    folders.push(PathBuf::from("/opt/homebrew/bin"));
    folders.push(PathBuf::from("/usr/local/bin"));
    for folder in folders {
        let candidate = folder.join("claude");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// The ending of a request that cannot be tried again.
fn failed_closed(failure: TurnFailure, words: &str) -> Ending {
    Ending {
        how: How::Failed(failure),
        words: Some(words.to_string()),
        reusable: false,
    }
}

/// A new request id for a control line.
fn new_id() -> String {
    format!("blank-{}", new_uuid())
}

/// A new random version 4 UUID.
fn new_uuid() -> String {
    let mut bytes = rand::random::<u128>().to_be_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut id = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        id.push(HEX[(byte >> 4) as usize] as char);
        id.push(HEX[(byte & 0x0f) as usize] as char);
    }
    id
}

/// A started program and the threads that talk to it.
struct Program {
    /// The running program and its group, shared so they can be ended while the waiter
    /// watches it.
    running: Arc<Mutex<crate::programs::Running>>,
    /// Where lines for its standard input go. `None` once its input is closed.
    text_in: Option<std::sync::mpsc::Sender<String>>,
    /// The lines it writes to its standard output, in order.
    lines: mpsc::UnboundedReceiver<String>,
    /// Told once when the program has ended and been collected.
    exited: mpsc::UnboundedReceiver<()>,
    /// Whether the program is known to have ended.
    gone: bool,
    /// The thread that reads its output.
    reader: Option<JoinHandle<()>>,
    /// The thread that writes its input.
    writer: Option<JoinHandle<()>>,
    /// The thread that waits for it to end.
    waiter: Option<JoinHandle<()>>,
    /// Whether it was already ended and its threads joined.
    cleaned: bool,
}

impl Program {
    /// Wraps a started program with the threads that talk to it.
    fn start(
        running: crate::programs::Running,
        mut stdin: ChildStdin,
        stdout: ChildStdout,
    ) -> Program {
        let running = Arc::new(Mutex::new(running));
        let (to_stdin, from_stdin) = std::sync::mpsc::channel::<String>();
        let writer = std::thread::spawn(move || {
            for line in from_stdin {
                if stdin.write_all(line.as_bytes()).is_err() {
                    break;
                }
                if stdin.flush().is_err() {
                    break;
                }
            }
        });
        let (line_tx, lines) = mpsc::unbounded_channel::<String>();
        let reader = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line_tx.send(line.clone()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        let (exit_tx, exited) = mpsc::unbounded_channel::<()>();
        let waiter = {
            let running = running.clone();
            std::thread::spawn(move || {
                loop {
                    let status = {
                        let mut guard = match running.lock() {
                            Ok(guard) => guard,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        guard.try_wait()
                    };
                    match status {
                        Ok(Some(_)) => {
                            let _ = exit_tx.send(());
                            break;
                        }
                        Ok(None) => std::thread::sleep(WATCH_WAIT),
                        Err(_) => {
                            let _ = exit_tx.send(());
                            break;
                        }
                    }
                }
            })
        };
        Program {
            running,
            text_in: Some(to_stdin),
            lines,
            exited,
            gone: false,
            reader: Some(reader),
            writer: Some(writer),
            waiter: Some(waiter),
            cleaned: false,
        }
    }

    /// Sends one JSON line to the program's standard input.
    fn send(&mut self, value: Value) -> bool {
        let Some(sender) = self.text_in.as_ref() else {
            return false;
        };
        let mut line = value.to_string();
        line.push('\n');
        sender.send(line).is_ok()
    }
}

/// The pieces a dropped program must end, and the threads to join afterwards. If the runtime
/// shuts down before the blocking task even starts, dropping this ends the program here.
struct Cleanup {
    running: Arc<Mutex<crate::programs::Running>>,
    reader: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
    waiter: Option<JoinHandle<()>>,
    done: bool,
}

impl Cleanup {
    fn run(mut self) {
        self.finish();
        self.done = true;
    }

    fn finish(&mut self) {
        {
            let mut running = match self.running.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            running.end();
        }
        for handle in [self.reader.take(), self.writer.take(), self.waiter.take()]
            .into_iter()
            .flatten()
        {
            let _ = handle.join();
        }
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if !self.done {
            self.finish();
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        self.text_in.take();
        let cleanup = Cleanup {
            running: Arc::clone(&self.running),
            reader: self.reader.take(),
            writer: self.writer.take(),
            waiter: self.waiter.take(),
            done: false,
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn_blocking(move || cleanup.run());
            }
            Err(_) => cleanup.run(),
        }
    }
}

/// Ends a running program on a blocking thread, so a runtime worker is not held up.
async fn end_running(running: &Arc<Mutex<crate::programs::Running>>) {
    let running = Arc::clone(running);
    let _ = tokio::task::spawn_blocking(move || {
        let mut running = match running.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        running.end();
    })
    .await;
}

/// Ends a program: closes its input, waits up to `patience` for it to end by itself, ends it
/// when it lingers, and joins its threads.
async fn shutdown(mut program: Program, patience: Duration) {
    program.text_in.take();
    if !program.gone {
        match tokio::time::timeout(patience, program.exited.recv()).await {
            Ok(_) => {}
            Err(_) => {
                end_running(&program.running).await;
                let _ = tokio::time::timeout(END_WAIT, program.exited.recv()).await;
            }
        }
    }
    let running = Arc::clone(&program.running);
    let handles = [
        program.reader.take(),
        program.writer.take(),
        program.waiter.take(),
    ];
    let _ = tokio::task::spawn_blocking(move || {
        {
            let mut running = match running.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            running.end();
        }
        for handle in handles.into_iter().flatten() {
            let _ = handle.join();
        }
    })
    .await;
    program.cleaned = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_choices_are_claude_codes_current_models() {
        let choices = choices_in(&json!({"models": [
            {"value": "default", "resolvedModel": "small-2", "displayName": "Default"},
            {"value": "big", "resolvedModel": "big-2", "displayName": "Big 2",
                "supportedEffortLevels": ["low", "high"]},
            {"value": "small", "resolvedModel": "small-2", "displayName": "Small 2",
                "supportedEffortLevels": ["low", "max"]},
            {"value": "big-1", "displayName": "Big 1", "overflow": true},
        ]}));
        let names = |list: &[Named]| list.iter().map(|one| one.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&choices.models), ["Big 2", "Small 2"]);
        assert_eq!(names(&choices.efforts), ["Low", "High", "Max"]);
        assert_eq!(choices.default_model.as_deref(), Some("small"));
    }

    #[test]
    fn a_result_line_says_how_the_request_ended() {
        let done = json!({
            "type": "result",
            "subtype": "success",
            "is_error": false,
            "result": "All done.",
        });
        let ending = result_ending(&done, false, false, false);
        assert_eq!(ending.how, How::Completed);
        assert_eq!(ending.words.as_deref(), Some("All done."));
        assert!(ending.reusable);

        let stopped = json!({
            "type": "result",
            "subtype": "error_during_execution",
            "is_error": true,
            "result": "",
        });
        let ending = result_ending(&stopped, true, false, false);
        assert_eq!(ending.how, How::Stopped);
        assert_eq!(ending.words, None);
        assert!(ending.reusable);

        let not_signed_in = json!({
            "type": "result",
            "subtype": "success",
            "is_error": true,
            "result": "Not logged in · Please run /login",
        });
        let ending = result_ending(&not_signed_in, false, true, false);
        assert_eq!(ending.how, How::Failed(TurnFailure::NotSignedIn));
        assert_eq!(
            ending.words.as_deref(),
            Some("Not logged in · Please run /login")
        );
        assert!(!ending.reusable);

        let limited = json!({
            "type": "result",
            "subtype": "error_during_execution",
            "is_error": true,
            "api_error_status": 429,
            "result": "Slow down.",
        });
        let ending = result_ending(&limited, false, false, true);
        assert_eq!(ending.how, How::Failed(TurnFailure::Limit));
        assert_eq!(ending.words.as_deref(), Some("Slow down."));
        assert!(ending.reusable);

        let empty = json!({
            "type": "result",
            "subtype": "error_during_execution",
            "is_error": true,
            "result": "",
        });
        let ending = result_ending(&empty, false, false, false);
        assert_eq!(ending.how, How::Failed(TurnFailure::Agent));
        assert_eq!(
            ending.words.as_deref(),
            Some("Claude Code could not do this.")
        );
        assert!(ending.reusable);
    }
}
